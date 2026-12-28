//! Sorts the cells that show an error, and compares the quarters.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::prelude::ToPrimitive;

use super::{
    CONDITIONS, Cause, CheckSheets, ErrorCell, INFO, Place, SPLIT,
    conditions::{Columns, Condition, header, number},
    rules::Findings,
};
use crate::{
    address::column_letters,
    layout::{Grid, HEADER_ROWS, text},
    quarter::Quarter,
};

/// Days from the first day of Excel's calendar to 1970-01-01.
pub(crate) const EXCEL_TO_1970: u32 = 25_569;

/// The error cells, sorted.
pub(super) struct Sorted {
    /// The columns with an error and what they show, by the row of an active
    /// condition.
    pub(super) conditions: BTreeMap<u32, Vec<(u32, String)>>,
    /// All others.
    rest: Vec<ErrorCell>,
    /// Checks of the conditions sheet that lost their columns, with the
    /// cell above their header that shows it.
    broken: BTreeMap<u32, u32>,
}

impl Sorted {
    pub(super) fn new<G: Grid>(
        sheets: &CheckSheets<'_, G>,
        columns: &Columns,
        conditions: &[Condition],
    ) -> Self {
        let broken: BTreeMap<u32, u32> = sheets
            .errors
            .iter()
            .filter(|cell| {
                cell.sheet == CONDITIONS && cell.row < columns.head && cell.code == "#REF!"
            })
            .map(|cell| (cell.column, cell.row))
            .collect();
        let active: BTreeSet<u32> = conditions
            .iter()
            .filter(|condition| condition.active)
            .map(|condition| condition.row)
            .collect();
        let mut sorted = Self {
            conditions: BTreeMap::new(),
            rest: Vec::new(),
            broken,
        };
        for cell in sheets.errors {
            let on_conditions = cell.sheet == CONDITIONS;
            if on_conditions && sorted.broken.contains_key(&cell.column) {
                continue;
            }
            if on_conditions && active.contains(&cell.row) {
                let name = header(sheets.conditions, columns.head, cell.column);
                sorted
                    .conditions
                    .entry(cell.row)
                    .or_default()
                    .push((cell.column, format!("{name}: {}", cell.code)));
            } else {
                sorted.rest.push(cell.clone());
            }
        }
        sorted
    }

    /// Lists what no condition depends on.
    pub(super) fn harmless<G: Grid>(&self, grid: &G, columns: &Columns, findings: &mut Findings) {
        for (&column, &row) in &self.broken {
            let name = header(grid, columns.head, column);
            findings.add(
                Cause::BrokenChecks,
                name.clone(),
                Place {
                    sheet: CONDITIONS.to_owned(),
                    cell: format!("{}{row}", column_letters(column)),
                    about: name,
                    shows: "#REF!".to_owned(),
                    ..Place::default()
                },
                None,
            );
        }
        // How often a column shows an error, and where first.
        let mut counts: BTreeMap<(&str, u32, &str), (u32, u32)> = BTreeMap::new();
        for cell in &self.rest {
            let (row, count) = counts
                .entry((&cell.sheet, cell.column, &cell.code))
                .or_insert((cell.row, 0));
            *row = cell.row.min(*row);
            *count += 1;
        }
        for ((sheet, column, code), (row, count)) in counts {
            let letters = column_letters(column);
            findings.add(
                Cause::Errors {
                    sheet: sheet.to_owned(),
                },
                letters.clone(),
                Place {
                    sheet: sheet.to_owned(),
                    cell: format!("{letters}{row}"),
                    about: String::new(),
                    shows: format!("{count} × {code}"),
                    ..Place::default()
                },
                None,
            );
        }
    }
}

/// The cell to the right of a label near the top of a sheet.
fn beside(grid: &impl Grid, label: &str) -> Option<(u32, u32)> {
    let (last_row, last_column) = grid.size();
    (1..=last_row.min(HEADER_ROWS))
        .flat_map(|row| (1..=last_column).map(move |column| (row, column)))
        .find(|&(row, column)| text(grid, row, column) == label)
        .map(|(row, column)| (row, column + 1))
}

/// The quarter the conditions sheet is set to, without its year, and its cell.
fn conditions_quarter(grid: &impl Grid) -> Option<(u8, (u32, u32))> {
    let at = beside(grid, "reporting Quarter")?;
    let quarter = text(grid, at.0, at.1);
    Some((quarter.strip_prefix('Q')?.trim().parse().ok()?, at))
}

/// The quarter of the month in the general settings, and its cell.
fn info_quarter(grid: &impl Grid) -> Option<(Quarter, (u32, u32))> {
    let at = beside(grid, "Reporting Month")?;
    let serial = number(&grid.content(at.0, at.1).value)?.to_u32()?;
    Some((Quarter::of_day(serial.checked_sub(EXCEL_TO_1970)?)?, at))
}

/// The quarter the conditions are set to, in the year of the settings.
pub(crate) fn quarter_of<G: Grid>(conditions: &G, info: &G) -> Option<Quarter> {
    Quarter::new(
        info_quarter(info)?.0.year(),
        conditions_quarter(conditions)?.0,
    )
}

/// Compares the quarters the sheets are set to; returns the conditions'.
pub(super) fn quarters<G: Grid>(
    sheets: &CheckSheets<'_, G>,
    findings: &mut Findings,
) -> Option<Quarter> {
    let cell = |(row, column)| format!("{}{row}", column_letters(column));
    let conditions = conditions_quarter(sheets.conditions).map(|(number, at)| (number, cell(at)));
    let info = info_quarter(sheets.info).map(|(quarter, at)| (quarter, cell(at)));
    let set: Vec<(u8, Place)> = [
        conditions.as_ref().map(|(number, cell)| {
            (
                *number,
                CONDITIONS,
                cell.clone(),
                "reporting Quarter",
                format!("Q{number}"),
            )
        }),
        info.as_ref().map(|(quarter, cell)| {
            (
                quarter.number(),
                INFO,
                cell.clone(),
                "Reporting Month",
                quarter.to_string(),
            )
        }),
        sheets.split.map(|quarter| {
            (
                quarter.number(),
                SPLIT,
                String::new(),
                "Posting date",
                quarter.to_string(),
            )
        }),
    ]
    .into_iter()
    .flatten()
    .map(|(number, sheet, cell, about, shows)| {
        let place = Place {
            sheet: sheet.to_owned(),
            cell,
            about: about.to_owned(),
            shows,
            ..Place::default()
        };
        (number, place)
    })
    .collect();
    let different: BTreeSet<u8> = set.iter().map(|(number, _)| *number).collect();
    if different.len() > 1 {
        for (_, place) in set {
            let member = format!("{} {}", place.sheet, place.shows);
            findings.add(Cause::Period, member, place, None);
        }
    }
    let year = info.map(|(quarter, _)| quarter).or(sheets.split)?.year();
    Quarter::new(year, conditions?.0)
}
