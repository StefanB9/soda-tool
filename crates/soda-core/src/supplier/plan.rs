//! Works out the cells of one supplier for one quarter.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;

use super::{GroupKey, SupplierChoices, SupplierRow, VatKey};
use crate::{
    country::Country,
    detail::DetailColumns,
    quarter::Quarter,
    report::{Report, ReportKey, ReportLine, ReportedVat},
    row::Figure,
    same_amount,
    split::Split,
    vat::{Vat, VatKind},
};

/// What the workbook copy says.
#[derive(Debug, Clone, Copy)]
pub struct Workbook<'a> {
    /// The rows for supplier reports.
    pub rows: &'a [SupplierRow],
    /// The columns per country and VAT.
    pub columns: &'a DetailColumns,
    /// The quarterly split.
    pub split: &'a Split,
}

/// How a cell compares with the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellState {
    /// It is empty.
    Empty,
    /// It has the report's figure.
    Same,
    /// It has another figure.
    Differs,
    /// It is empty, but another VAT column of the country has a figure that
    /// the report does not explain: filling it could count purchases twice.
    Elsewhere,
    /// It has a formula or a text, which the app never replaces.
    Protected,
}

/// A cell and its figure from the reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCell {
    /// The row's number in the sheet.
    pub row: u32,
    /// The column, counted from 1.
    pub column: u32,
    /// What to remember if the user changes the VAT column.
    pub key: VatKey,
    /// The kind of VAT.
    pub vat: Vat,
    /// The figure from the reports.
    pub amount: Decimal,
    /// What the cell holds.
    pub current: Figure,
    /// The figure of the same part of the quarter before, in this VAT column.
    pub previous: Option<Decimal>,
    /// How the two compare.
    pub state: CellState,
}

/// Why a supplier cannot be filled yet.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Open {
    /// The report's lines do not add up to its own total.
    Total(ReportKey),
    /// The report is for another year.
    Year(ReportKey, u16),
    /// The report has nothing for these months (1 to 12) of the quarter.
    Months(ReportKey, Vec<u8>),
    /// The user has not said which rows a product group belongs to.
    Group(ReportKey, String),
    /// A country without a fulfilment centre.
    Country(ReportKey, String),
    /// No row with this name takes the month.
    Row(String, u8),
    /// The row is kept in another currency than the report.
    Currency(ReportKey, u32),
    /// Nothing says which VAT column to use.
    Vat(VatKey),
}

/// One supplier's quarter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SupplierPlan {
    /// The cells, by row and column.
    pub cells: Vec<PlannedCell>,
    /// Cells with an amount that no report explains, by row and column.
    pub unexplained: Vec<(u32, u32)>,
    /// What is missing. Nothing may be filled while there is something.
    pub open: Vec<Open>,
    /// What the reports have for the quarter.
    pub total: Decimal,
}

/// The cells, by row and column, with their amounts.
type Sums = BTreeMap<(u32, u32), (VatKey, Vat, Decimal)>;

/// Works out a supplier's cells for `quarter` from all its reports.
pub fn plan(
    supplier_id: &str,
    reports: &[&Report],
    workbook: Workbook<'_>,
    choices: &SupplierChoices,
    quarter: Quarter,
) -> SupplierPlan {
    let rows: Vec<&SupplierRow> = workbook
        .rows
        .iter()
        .filter(|row| row.key.supplier_id == supplier_id)
        .collect();
    let mut open = BTreeSet::new();
    let mut total = Decimal::ZERO;
    let mut sums = Sums::new();
    for report in reports {
        check(report, quarter, &mut open);
        let lines = report
            .lines
            .iter()
            .filter(|line| quarter.months().contains(&line.month));
        for line in lines {
            total += line.amount;
            match place(line, report, &rows, workbook, choices, quarter) {
                Ok((cell, key, vat)) => {
                    sums.entry(cell).or_insert((key, vat, Decimal::ZERO)).2 += line.amount;
                }
                Err(missing) => {
                    open.insert(missing);
                }
            }
        }
    }
    let names: BTreeSet<&str> = choices
        .rows
        .iter()
        .filter(|(group, _)| reports.iter().any(|report| report.key() == group.report))
        .map(|(_, name)| name.as_str())
        .collect();
    let unexplained = unexplained(&rows, &names, workbook.columns, quarter, &sums);
    let cells = sums
        .into_iter()
        .filter_map(|((row, column), (key, vat, amount))| {
            let row = rows.iter().find(|candidate| candidate.row == row)?;
            // Amounts come from `f64` cells: this cuts off their tail.
            let amount = amount.round_dp(6);
            let current = row.figures.get(&column).cloned().unwrap_or_default();
            let elsewhere = || {
                unexplained.iter().any(|&(other, column)| {
                    other == row.row
                        && workbook
                            .columns
                            .iter()
                            .any(|c| c.column == column && c.country == key.country)
                })
            };
            let state = compare(&current, amount, elsewhere);
            Some(PlannedCell {
                row: row.row,
                column,
                previous: previous(&rows, row, workbook.columns, quarter, key.country, vat),
                key,
                vat,
                amount,
                current,
                state,
            })
        })
        .collect();
    SupplierPlan {
        cells,
        unexplained,
        open: open.into_iter().collect(),
        total: total.round_dp(6),
    }
}

/// The cell that a report's line counts in, or what is missing to find it.
fn place(
    line: &ReportLine,
    report: &Report,
    rows: &[&SupplierRow],
    workbook: Workbook<'_>,
    choices: &SupplierChoices,
    quarter: Quarter,
) -> Result<((u32, u32), VatKey, Vat), Open> {
    let group = GroupKey {
        report: report.key(),
        group: line.group.clone(),
    };
    let Some(name) = choices.rows.get(&group) else {
        return Err(Open::Group(group.report, group.group));
    };
    let report_key = group.report;
    let Some(country) = line.country else {
        return Err(Open::Country(report_key, line.place.clone()));
    };
    let row = rows
        .iter()
        .find(|row| row.name == *name && row.months.contains(&line.month))
        .ok_or_else(|| Open::Row(name.clone(), line.month))?;
    let rates_count = choices
        .rates_count
        .get(&report_key)
        .copied()
        .unwrap_or_default();
    if row.currency != report.currency {
        return Err(Open::Currency(report_key, row.row));
    }
    let key = VatKey {
        supplier_id: row.key.supplier_id.clone(),
        name: name.clone(),
        country,
        reported: match line.vat {
            ReportedVat::Rate(_) if !rates_count => ReportedVat::Unknown,
            vat => vat,
        },
    };
    choices
        .vats
        .get(&key)
        .copied()
        .or_else(|| vat(workbook.split, &row.vendor, &key))
        .and_then(|vat| workbook.columns.find(quarter.number(), country, vat))
        .map(|column| ((row.row, column.column), key.clone(), column.vat))
        .ok_or(Open::Vat(key))
}

/// Compares a cell with its new amount; `elsewhere` says whether the country
/// has an unexplained amount in another column.
fn compare(current: &Figure, amount: Decimal, elsewhere: impl Fn() -> bool) -> CellState {
    match current {
        Figure::Number(typed) if same_amount(*typed, amount) => CellState::Same,
        Figure::Number(_) => CellState::Differs,
        Figure::Amount(_) | Figure::Protected => CellState::Protected,
        Figure::Empty if elsewhere() => CellState::Elsewhere,
        Figure::Empty => CellState::Empty,
    }
}

/// Checks a report on its own.
fn check(report: &Report, quarter: Quarter, open: &mut BTreeSet<Open>) {
    let key = report.key();
    if !report.adds_up() {
        open.insert(Open::Total(key.clone()));
    }
    if report.year != quarter.year() {
        open.insert(Open::Year(key.clone(), report.year));
    }
    let missing: Vec<u8> = quarter
        .months()
        .into_iter()
        .filter(|month| !report.lines.iter().any(|line| line.month == *month))
        .collect();
    if !missing.is_empty() {
        open.insert(Open::Months(key, missing));
    }
}

/// The kind of VAT: what the report says, or else the worst case among the
/// vendor's bookings.
fn vat(split: &Split, vendor: &str, key: &VatKey) -> Option<Vat> {
    let uncharged = || split.worst_of(vendor, key.country, |vat| vat.kind() != VatKind::Charged);
    match key.reported {
        ReportedVat::Unknown => split.worst(vendor, key.country),
        ReportedVat::Rate(percent) if percent.is_zero() => uncharged(),
        ReportedVat::Rate(percent) => Vat::new(percent, true),
        ReportedVat::CrossBorder => uncharged(),
        // Without a charged booking the highest rate is the domestic one.
        ReportedVat::Domestic => split
            .worst_of(vendor, key.country, |vat| vat.kind() == VatKind::Charged)
            .or_else(|| {
                split
                    .worst(vendor, key.country)
                    .filter(|vat| vat.kind() != VatKind::Import)
                    .and_then(|vat| Vat::new(Decimal::new(vat.rate().into(), 1), true))
            }),
    }
}

/// The cells of the reports' rows with an amount that no report explains.
fn unexplained(
    rows: &[&SupplierRow],
    names: &BTreeSet<&str>,
    columns: &DetailColumns,
    quarter: Quarter,
    sums: &Sums,
) -> Vec<(u32, u32)> {
    let of_quarter = |column: u32| {
        columns
            .iter()
            .any(|c| c.column == column && c.quarter == quarter.number())
    };
    rows.iter()
        .filter(|row| names.contains(row.name.as_str()))
        .flat_map(|row| {
            row.figures
                .iter()
                .map(|(column, figure)| (row.row, *column, figure))
        })
        .filter(|(row, column, figure)| {
            let nothing = matches!(figure, Figure::Number(amount) if amount.is_zero());
            !nothing && of_quarter(*column) && !sums.contains_key(&(*row, *column))
        })
        .map(|(row, column, _)| (row, column))
        .collect()
}

/// The figure for the same part of the quarter before.
fn previous(
    rows: &[&SupplierRow],
    row: &SupplierRow,
    columns: &DetailColumns,
    quarter: Quarter,
    country: Country,
    vat: Vat,
) -> Option<Decimal> {
    let earlier = quarter
        .number()
        .checked_sub(1)
        .filter(|number| *number > 0)?;
    let month = quarter
        .months()
        .into_iter()
        .find(|month| row.months.contains(month))?
        - 3;
    let column = columns.find(earlier, country, vat)?.column;
    rows.iter()
        .find(|other| other.name == row.name && other.months.contains(&month))?
        .figures
        .get(&column)?
        .amount()
}
