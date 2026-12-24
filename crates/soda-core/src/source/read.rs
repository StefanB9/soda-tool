//! Reads the figures of both sides.

mod lists;
mod shares;

use std::collections::BTreeSet;

pub(super) use self::lists::{has_weights, lost_growth};
use self::{
    lists::{growth, talks, weights_here, weights_there},
    shares::{ShareTable, bookings},
};
use super::{Data, Entries, Entry};
use crate::{
    calendar::MONTHS,
    error::CoreError,
    layout::{Grid, HEADER_ROWS, Value, text},
    quarter::Quarter,
    rates,
};

const SUPPLIER: &str = "Supplier (manual)";
const CONTRACTOR: &str = "Contractor";
const ORGANISATION: &str = "Pur. Org.";
const COMPANY: &str = "Company code";
const COMPANY_NAME: &str = "company Code Name";
const VENDOR: &str = "Vendor";
const CURRENCY: &str = "Document foreign currency";
const YEAR: &str = "Calendar year";

/// The figures of the workbook and of the source.
pub(super) fn both<G: Grid>(
    data: Data,
    workbook: &G,
    source: &G,
    quarter: Quarter,
) -> Result<(Entries, Entries), CoreError> {
    let year = quarter.year();
    match data {
        Data::Volumes | Data::Estimates => {
            let mut columns = volume_columns(data, year);
            keep_present(workbook, &mut columns)?;
            Ok((
                volumes(workbook, "Sum of ", &columns)?,
                volumes(source, "", &columns)?,
            ))
        }
        Data::Currency => Ok((currency_here(workbook)?, currency_there(source, year)?)),
        Data::Rates => {
            let here = rates_here(workbook, year)?;
            let there = rates_there(source, year, &here)?;
            Ok((here, there))
        }
        Data::Split | Data::SplitYear => {
            let table = ShareTable::find(workbook)?;
            let there = bookings(source, &table, quarter, data == Data::SplitYear)?;
            Ok((table.entries(workbook), there))
        }
        Data::Talks => talks(workbook, source, year),
        Data::Growth => Ok((growth(workbook)?, growth(source)?)),
        Data::Weights => Ok((weights_here(workbook, year)?, weights_there(source, year)?)),
    }
}

/// The first row with all these headers, and their columns.
fn columns<const N: usize>(
    grid: &impl Grid,
    names: [&str; N],
) -> Result<(u32, [u32; N]), CoreError> {
    let (last_row, last_column) = grid.size();
    let mut missing = names.first().copied().unwrap_or_default();
    // The row with most of the headers says best what is missing.
    let mut most = 0;
    for row in 1..=last_row.min(HEADER_ROWS) {
        let headers: Vec<String> = (1..=last_column)
            .map(|column| text(grid, row, column))
            .collect();
        let found = names.map(|name| {
            (1..)
                .zip(&headers)
                .find(|(_, header)| header.eq_ignore_ascii_case(name))
                .map(|(column, _)| column)
        });
        let count = found.iter().flatten().count();
        if count == N {
            return Ok((row, found.map(Option::unwrap_or_default)));
        }
        if count > most {
            most = count;
            let lost = names
                .iter()
                .zip(&found)
                .find(|(_, column)| column.is_none());
            missing = lost.map_or(missing, |(name, _)| *name);
        }
    }
    Err(CoreError::NoColumn(missing.to_owned()))
}

/// The suppliers' names next to figures that are known by vendor numbers.
struct Names(Option<u32>);

impl Names {
    fn find(grid: &impl Grid, head: u32) -> Self {
        Self((1..=grid.size().1).find(|&column| text(grid, head, column) == SUPPLIER))
    }

    /// "Acme: " for a row of Acme's.
    fn prefix(&self, grid: &impl Grid, row: u32) -> String {
        self.0
            .map(|column| text(grid, row, column))
            .filter(|name| !name.is_empty())
            .map_or_else(String::new, |name| format!("{name}: "))
    }
}

/// The columns to compare, with their month.
fn volume_columns(data: Data, year: u16) -> Vec<(String, Option<u8>)> {
    if data == Data::Estimates {
        return vec![(format!("PV {year} YE (est.)"), None)];
    }
    (1..)
        .zip(MONTHS)
        .map(|(month, name)| {
            let short = name.get(..3).unwrap_or(name);
            (format!("PV {short} {:02}", year % 100), Some(month))
        })
        .collect()
}

/// Leaves out the columns the workbook doesn't have, such as later months.
fn keep_present(grid: &impl Grid, wanted: &mut Vec<(String, Option<u8>)>) -> Result<(), CoreError> {
    let (head, _) = columns(grid, [SUPPLIER, CONTRACTOR])?;
    let headers: BTreeSet<String> = (1..=grid.size().1)
        .map(|column| text(grid, head, column).to_lowercase())
        .collect();
    let first = wanted.first().map(|(name, _)| name.clone());
    wanted.retain(|(name, _)| headers.contains(&format!("sum of {}", name.to_lowercase())));
    match first {
        Some(first) if wanted.is_empty() => Err(CoreError::NoColumn(format!("Sum of {first}"))),
        _ => Ok(()),
    }
}

fn volumes(
    grid: &impl Grid,
    prefix: &str,
    wanted: &[(String, Option<u8>)],
) -> Result<Entries, CoreError> {
    let (head, [supplier, contractor]) = columns(grid, [SUPPLIER, CONTRACTOR])?;
    let (last_row, last_column) = grid.size();
    let mut found = Vec::with_capacity(wanted.len());
    for (name, month) in wanted {
        let header = format!("{prefix}{name}");
        let column = (1..=last_column)
            .find(|&column| text(grid, head, column).eq_ignore_ascii_case(&header))
            .ok_or(CoreError::NoColumn(header))?;
        found.push((column, name, *month));
    }
    let mut entries = Entries::default();
    for row in head + 1..=last_row {
        let (supplier, contractor) = (text(grid, row, supplier), text(grid, row, contractor));
        // Totals have no contractor.
        if supplier.is_empty() || contractor.is_empty() {
            continue;
        }
        for &(column, name, month) in &found {
            entries.add(Entry {
                about: format!("{supplier}-{contractor}, {name}"),
                month,
                value: grid.content(row, column).value,
                cell: (row, column),
            });
        }
    }
    Ok(entries)
}

fn month(text: &str) -> Option<u8> {
    text.parse().ok().filter(|month| (1..=12).contains(month))
}

fn currency_here(grid: &impl Grid) -> Result<Entries, CoreError> {
    let (head, [company, vendor, currency]) = columns(grid, [COMPANY, VENDOR, CURRENCY])?;
    let (last_row, last_column) = grid.size();
    let months: Vec<(u32, u8)> = (currency + 1..=last_column)
        .map(|column| (column, text(grid, head, column)))
        // Sums per quarter follow the months.
        .take_while(|(_, header)| header.is_empty() || month(header).is_some())
        .filter_map(|(column, header)| Some((column, month(&header)?)))
        .collect();
    let suppliers = Names::find(grid, head);
    let mut entries = Entries::default();
    for row in head + 1..=last_row {
        let names = [company, vendor, currency].map(|column| text(grid, row, column));
        if names.iter().any(String::is_empty) {
            continue;
        }
        let supplier = suppliers.prefix(grid, row);
        for &(column, month) in &months {
            entries.add_named(
                &supplier,
                Entry {
                    about: format!("{}, month {month}", names.join(", ")),
                    month: Some(month),
                    value: grid.content(row, column).value,
                    cell: (row, column),
                },
            );
        }
    }
    Ok(entries)
}

fn currency_there(grid: &impl Grid, year: u16) -> Result<Entries, CoreError> {
    let (head, [years, period, company, vendor, currency, amount]) = columns(
        grid,
        [
            YEAR,
            "Posting period",
            COMPANY,
            VENDOR,
            CURRENCY,
            "PV doc curr.",
        ],
    )?;
    let year = year.to_string();
    let suppliers = Names::find(grid, head);
    let mut entries = Entries::default();
    for row in head + 1..=grid.size().0 {
        if text(grid, row, years) != year {
            continue;
        }
        let Some(month) = month(&text(grid, row, period)) else {
            continue;
        };
        let names = [company, vendor, currency].map(|column| text(grid, row, column));
        entries.add_named(
            &suppliers.prefix(grid, row),
            Entry {
                about: format!("{}, month {month}", names.join(", ")),
                month: Some(month),
                value: grid.content(row, amount).value,
                cell: (row, amount),
            },
        );
    }
    Ok(entries)
}

fn rate(currency: &str, month: u8, value: Value, cell: (u32, u32)) -> Entry {
    Entry {
        about: format!("{currency}, month {month}"),
        month: Some(month),
        value,
        cell,
    }
}

fn rates_here(grid: &impl Grid, year: u16) -> Result<Entries, CoreError> {
    let mut entries = Entries::default();
    for (currency, (_, month), cell) in rates::cells(grid)?
        .into_iter()
        .filter(|(_, (of, _), _)| *of == year)
    {
        let value = grid.content(cell.0, cell.1).value;
        entries.add(rate(&currency, month, value, cell));
    }
    Ok(entries)
}

/// The rates that the workbook has, too: its source knows more currencies.
fn rates_there(grid: &impl Grid, year: u16, here: &Entries) -> Result<Entries, CoreError> {
    let (head, [months]) = columns(grid, ["Month"])?;
    let (last_row, last_column) = grid.size();
    let mut entries = Entries::default();
    for row in head + 1..=last_row {
        let Some((of, month)) = rates::first_of_month(&grid.content(row, months).value) else {
            continue;
        };
        if of != year {
            continue;
        }
        for column in months + 1..=last_column {
            let value = grid.content(row, column).value;
            let entry = rate(&text(grid, head, column), month, value, (row, column));
            if here.0.contains_key(&entry.about.to_lowercase()) {
                entries.add(entry);
            }
        }
    }
    Ok(entries)
}

/// True for the figure of a month after the quarter.
pub(super) fn is_running(month: Option<u8>, quarter: Quarter) -> bool {
    month.is_some_and(|month| month > quarter.months()[2])
}
