//! Finds conditions whose level formulas refer to each other.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;

use super::{LevelGroup, Linked, Total};
use crate::{
    address::own_rows,
    check::{head_row, header, is_active, is_condition, number},
    error::CoreError,
    layout::{Formula, Grid, text},
};

/// The columns that show how levels are shared.
struct Columns {
    id: u32,
    supplier: u32,
    currency: u32,
    agreement: u32,
    excluded: u32,
    levels: Vec<u32>,
    /// The growth and the number of the level reached.
    results: Vec<u32>,
    /// The base columns by their year.
    bases: BTreeMap<u16, u32>,
}

impl Columns {
    fn find(grid: &impl Grid, head: u32) -> Result<Self, CoreError> {
        let headers: Vec<(u32, String)> = (1..=grid.size().1)
            .map(|column| (column, header(grid, head, column)))
            .collect();
        let named = |name: &str| {
            let found = headers.iter().find(|(_, header)| header == name);
            found
                .map(|(column, _)| *column)
                .ok_or_else(|| CoreError::NoColumn(name.to_owned()))
        };
        Ok(Self {
            id: named("Condition ID")?,
            supplier: named("Supplier (manual)")?,
            currency: named("Currency (manual)")?,
            agreement: named("status of agreement (categorisation)")?,
            excluded: named("Condition to be not considered")?,
            levels: headers
                .iter()
                .filter(|(_, header)| header.starts_with("Growth level "))
                .map(|(column, _)| *column)
                .collect(),
            results: vec![named("% Growth of PV")?, named("Reached Level")?],
            bases: headers
                .iter()
                .filter_map(|(column, header)| {
                    Some((header.strip_prefix("Base ")?.parse().ok()?, *column))
                })
                .collect(),
        })
    }
}

/// Every group of at least two conditions that count, from top to bottom.
pub(super) fn linked<G: Grid>(grid: &G) -> Result<Vec<Linked>, CoreError> {
    let head = head_row(grid)?;
    let columns = Columns::find(grid, head)?;
    let rows: BTreeSet<u32> = (head + 1..=grid.size().0)
        .filter(|&row| {
            is_condition(
                &text(grid, row, columns.id),
                &text(grid, row, columns.supplier),
            )
        })
        .collect();
    let mut groups: Vec<BTreeSet<u32>> = Vec::new();
    for &row in &rows {
        let mut group = BTreeSet::from([row]);
        for &column in columns.levels.iter().chain(&columns.results) {
            if let Some(Formula::Own(formula)) = grid.content(row, column).formula {
                group.extend(own_rows(&formula).iter().filter(|row| rows.contains(row)));
            }
        }
        if group.len() > 1 {
            // A link can join groups found before.
            groups.retain(|other| {
                let apart = other.is_disjoint(&group);
                if !apart {
                    group.extend(other);
                }
                apart
            });
            groups.push(group);
        }
    }
    groups.sort();
    Ok(groups
        .iter()
        .filter_map(|group| describe(grid, &columns, group))
        .collect())
}

fn describe(grid: &impl Grid, columns: &Columns, rows: &BTreeSet<u32>) -> Option<Linked> {
    let counts = |row| {
        is_active(
            &text(grid, row, columns.agreement),
            &text(grid, row, columns.excluded),
        )
    };
    // A total has no number, or it is switched off.
    let (active, others): (Vec<u32>, Vec<u32>) = rows
        .iter()
        .partition(|&&row| counts(row) && !text(grid, row, columns.id).is_empty());
    if active.len() < 2 {
        return None;
    }
    let members = active
        .iter()
        .map(|&row| text(grid, row, columns.id))
        .collect();
    let levels = columns
        .levels
        .iter()
        .map_while(|&column| level(grid, column, rows))
        .collect();
    let volume = |row, column: Option<&u32>| number(&grid.content(row, *column?).value);
    let mut bases = columns.bases.values().rev();
    let (now, before) = (bases.next(), bases.next());
    Some(Linked {
        group: LevelGroup {
            members,
            // The formulas convert everything to the first row's currency.
            currency: text(grid, *rows.first()?, columns.currency),
            levels,
        },
        total: others.first().map(|&row| Total {
            row,
            counts: counts(row),
            volume: volume(row, now),
            last_year: volume(row, before),
        }),
    })
}

/// A level typed into one of the rows, or else named in a formula: such a
/// formula shows 1 instead of the level once it is reached.
fn level(grid: &impl Grid, column: u32, rows: &BTreeSet<u32>) -> Option<Decimal> {
    let cells: Vec<_> = rows.iter().map(|&row| grid.content(row, column)).collect();
    cells
        .iter()
        .filter(|cell| cell.formula.is_none())
        .find_map(|cell| number(&cell.value))
        .or_else(|| {
            cells.iter().find_map(|cell| match &cell.formula {
                Some(Formula::Own(formula)) => level_in(formula),
                _ => None,
            })
        })
}

/// The number a formula compares with, or else multiplies with.
fn level_in(formula: &str) -> Option<Decimal> {
    let after = |sign: fn(char) -> bool| {
        formula.match_indices(sign).find_map(|(at, sign)| {
            let rest = formula.get(at + sign.len()..)?;
            let rest = rest.strip_prefix('=').unwrap_or(rest);
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.');
            rest.get(..end.unwrap_or(rest.len()))?.parse().ok()
        })
    };
    after(|c| matches!(c, '<' | '>')).or_else(|| after(|c| c == '*'))
}
