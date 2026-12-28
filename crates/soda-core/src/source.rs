//! Compares the workbook's sheets with the files their queries read.

mod read;
#[cfg(test)]
mod tests;

use std::{cmp::Reverse, collections::BTreeMap};

use rust_decimal::Decimal;

use crate::{
    address::column_letters,
    amount::amount_text,
    check::{Cause, Finding, Place},
    error::CoreError,
    layout::{Grid, Value},
    quarter::Quarter,
};

/// Data that a sheet takes over from another file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Data {
    /// Purchase volumes per month in euros.
    Volumes,
    /// Purchase volumes estimated for the year.
    Estimates,
    /// Purchase volumes per month in the supplier's currency.
    Currency,
    /// Monthly exchange rates.
    Rates,
    /// The quarter's shares per VAT account.
    Split,
    /// The shares per VAT account since January.
    SplitYear,
    /// What was agreed with the suppliers for the year.
    Talks,
    /// Sales growth.
    Growth,
    /// Weights sold.
    Weights,
}

impl Data {
    /// All of them.
    pub const ALL: [Self; 9] = [
        Self::Volumes,
        Self::Estimates,
        Self::Currency,
        Self::Rates,
        Self::Split,
        Self::SplitYear,
        Self::Talks,
        Self::Growth,
        Self::Weights,
    ];

    /// The sheet with the data in its file.
    pub fn source_sheet(self) -> &'static str {
        match self {
            Self::Volumes | Self::Estimates => "Supplier-Data-Liste",
            Self::Currency => "EKV_DNA",
            Self::Rates => "x-rates NEW",
            Self::Split | Self::SplitYear => "Lagersplit",
            Self::Talks => "Status details",
            Self::Growth => "Net Sales",
            Self::Weights => "DnA",
        }
    }

    /// The workbook's sheet with the data; `None` if only its columns tell.
    pub fn sheet(self) -> Option<&'static str> {
        match self {
            Self::Volumes | Self::Estimates => Some("Base Data"),
            Self::Currency => Some("PV in supplier currency"),
            Self::Rates => Some("Info"),
            Self::Split => Some("FC Split quarterly"),
            Self::SplitYear => Some("FC Split annually"),
            Self::Talks => Some("SAT_ESTIMATIONS"),
            Self::Growth => Some("Net Sales Growth Supplier List"),
            Self::Weights => None,
        }
    }
}

/// A figure on one of the two sides.
#[derive(Debug, Clone, Default)]
struct Entry {
    /// What it is about, for the reader.
    about: String,
    /// Its month, if it is a month's figure.
    month: Option<u8>,
    value: Value,
    /// Its row and column.
    cell: (u32, u32),
}

/// Figures by what they are about, without regard to capitals.
#[derive(Debug, Default)]
struct Entries(BTreeMap<String, Entry>);

impl Entries {
    /// Adds a figure; numbers about the same are added up.
    fn add(&mut self, entry: Entry) {
        self.add_as(entry.about.to_lowercase(), entry);
    }

    /// Adds a figure with a supplier's name in front, which can be written
    /// differently on the other side.
    fn add_named(&mut self, supplier: &str, entry: Entry) {
        let key = entry.about.to_lowercase();
        let about = format!("{supplier}{}", entry.about);
        self.add_as(key, Entry { about, ..entry });
    }

    fn add_as(&mut self, key: String, entry: Entry) {
        let known = self.0.entry(key).or_default();
        if let (Value::Number(sum), Value::Number(more)) = (&mut known.value, &entry.value) {
            *sum += more;
        } else if is_nothing(&known.value) {
            *known = entry;
        }
    }
}

/// Compares a sheet with its source. Months after the workbook's quarter are
/// still running and get a finding of their own.
pub fn compare_source<G: Grid>(
    data: Data,
    (sheet, workbook): (&str, &G),
    source: &G,
    quarter: Quarter,
) -> Result<Vec<Finding>, CoreError> {
    let place = |cell: String, about: String, shows: String| Place {
        sheet: sheet.to_owned(),
        cell,
        about,
        shows,
        ..Place::default()
    };
    if data == Data::Growth && read::lost_growth(workbook)? {
        let lost = "the columns with the net sales are missing".to_owned();
        let places = vec![place(String::new(), String::new(), lost)];
        return Ok(vec![outdated(data, false, places)]);
    }
    let (mut here, there) = read::both(data, workbook, source, quarter)?;
    let mut pairs: Vec<(Entry, Value)> = Vec::new();
    for (key, entry) in there.0 {
        match here.0.remove(&key) {
            Some(known) => pairs.push((known, entry.value)),
            None => pairs.push((
                Entry {
                    value: Value::Empty,
                    cell: (0, 0),
                    ..entry.clone()
                },
                entry.value,
            )),
        }
    }
    pairs.extend(here.0.into_values().map(|entry| (entry, Value::Empty)));
    pairs.retain(|(entry, there)| !is_same(&entry.value, there));
    pairs.sort_by_cached_key(|(entry, there)| Reverse(distance(&entry.value, there)));
    let (running, closed): (Vec<_>, Vec<_>) = pairs
        .into_iter()
        .partition(|(entry, _)| read::is_running(entry.month, quarter));
    Ok([(false, closed), (true, running)]
        .into_iter()
        .filter(|(_, pairs)| !pairs.is_empty())
        .map(|(running, pairs)| {
            let places = pairs.into_iter().map(|(entry, there)| {
                let shows = format!(
                    "{} here, {} in the file",
                    shown(data, &entry.value),
                    shown(data, &there)
                );
                let cell = match entry.cell {
                    (0, _) => String::new(),
                    (row, column) => format!("{}{row}", column_letters(column)),
                };
                place(cell, entry.about, shows)
            });
            outdated(data, running, places.collect())
        })
        .collect())
}

fn outdated(data: Data, running: bool, places: Vec<Place>) -> Finding {
    Finding {
        cause: Cause::Outdated { data, running },
        members: places.iter().map(|place| place.about.clone()).collect(),
        places,
        effect: None,
    }
}

/// True if two figures differ at most by rounding. An empty cell is 0.
fn is_same(a: &Value, b: &Value) -> bool {
    if is_nothing(a) && is_nothing(b) {
        return true;
    }
    match (a, b) {
        (Value::Text(a), Value::Text(b)) => a.trim() == b.trim(),
        (Value::Number(_) | Value::Empty, Value::Number(_) | Value::Empty) => {
            let largest = number(a).abs().max(number(b).abs());
            // Rates and shares are small, amounts are not.
            let limit = if largest < Decimal::TEN {
                Decimal::new(1, 6)
            } else {
                Decimal::new(1, 2)
            };
            distance(a, b) <= limit
        }
        _ => a == b,
    }
}

fn number(value: &Value) -> Decimal {
    match value {
        Value::Number(number) => *number,
        _ => Decimal::ZERO,
    }
}

fn distance(a: &Value, b: &Value) -> Decimal {
    (number(a) - number(b)).abs()
}

/// A value for the reader.
fn shown(data: Data, value: &Value) -> String {
    let is_small = matches!(
        data,
        Data::Rates | Data::Split | Data::SplitYear | Data::Talks
    );
    match value {
        Value::Empty => "nothing".to_owned(),
        Value::Number(number) if is_small && number.abs() < Decimal::TEN => {
            number.round_dp(6).normalize().to_string()
        }
        Value::Number(number) => amount_text(*number),
        Value::Text(text) if text.trim().is_empty() => "nothing".to_owned(),
        Value::Text(text) | Value::Error(text) => text.trim().to_owned(),
        Value::Other => "yes or no".to_owned(),
    }
}

/// True for a sheet with the weights sold, whose name is not fixed.
pub fn has_weights(grid: &impl Grid) -> bool {
    read::has_weights(grid)
}

/// The workbook's queries that filter on another year than `year`, given
/// their program text.
pub fn wrong_years(queries: &str, year: u16) -> Vec<Finding> {
    // The first part is the section's name.
    queries
        .split("\nshared ")
        .skip(1)
        .filter_map(|query| {
            let (name, program) = query.split_once('=')?;
            let years = filtered_years(program);
            let wrong = years.first().filter(|_| !years.contains(&year))?;
            let name = name.trim();
            let name = name
                .strip_prefix("#\"")
                .and_then(|name| name.strip_suffix('"'))
                .unwrap_or(name);
            Some(Finding {
                cause: Cause::QueryYear {
                    query: name.to_owned(),
                    year: *wrong,
                },
                members: [wrong.to_string()].into(),
                places: Vec::new(),
                effect: None,
            })
        })
        .collect()
}

/// The years a query compares a column such as `[Year]` with.
fn filtered_years(program: &str) -> Vec<u16> {
    program
        .to_ascii_lowercase()
        .split("year]")
        .skip(1)
        .filter_map(|rest| {
            let value = rest.trim_start().strip_prefix('=')?.trim_start();
            value.trim_start_matches('"').get(..4)?.parse().ok()
        })
        .collect()
}

fn is_nothing(value: &Value) -> bool {
    match value {
        Value::Empty => true,
        Value::Number(number) => number.is_zero(),
        Value::Text(text) => text.trim().is_empty(),
        Value::Error(_) | Value::Other => false,
    }
}
