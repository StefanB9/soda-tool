//! The workbook's table of monthly exchange rates.

use std::collections::BTreeMap;

use rust_decimal::prelude::ToPrimitive;

use crate::{
    address::{column_letters, sheet_name},
    calendar::date,
    error::CoreError,
    layout::{Grid, HEADER_ROWS, Value, text},
    quarter::Quarter,
};

/// A quarter's rates for one currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuarterRates {
    /// The three cells, such as `Info!$T$4:$V$4`.
    pub cells: String,
    /// The months (1 to 12) whose rate is not there yet.
    pub missing: Vec<u8>,
}

/// Every quarter's rates, by currency.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rates {
    quarters: BTreeMap<(String, Quarter), QuarterRates>,
}

impl Rates {
    /// Reads the table: a row with the first day of each month, and below it
    /// a row per currency, labelled such as "Average of USD".
    pub fn read(grid: &impl Grid, sheet: &str) -> Result<Self, CoreError> {
        let Header {
            row: head,
            first_column: first,
            months,
        } = months(grid).ok_or(CoreError::MissingHeader("table of monthly rates"))?;
        let sheet = sheet_name(sheet);
        let mut quarters = BTreeMap::new();
        // The table ends at the first row that is not a currency's.
        for row in head + 1.. {
            let Some(currency) = currency(&text(grid, row, first - 1)) else {
                break;
            };
            for (column, &(year, month)) in (first..).zip(&months) {
                let Some(quarter) = Quarter::of_month(year, month) else {
                    continue;
                };
                let [start, _, end] = quarter.months();
                if month != start || !months.contains(&(year, end)) {
                    continue;
                }
                let missing = (column..)
                    .zip(quarter.months())
                    .filter(|(column, _)| {
                        !matches!(grid.content(row, *column).value, Value::Number(_))
                    })
                    .map(|(_, month)| month)
                    .collect();
                let (from, to) = (column_letters(column), column_letters(column + 2));
                quarters.insert(
                    (currency.clone(), quarter),
                    QuarterRates {
                        cells: format!("{sheet}!${from}${row}:${to}${row}"),
                        missing,
                    },
                );
            }
        }
        Ok(Self { quarters })
    }

    /// A currency's rates for a quarter.
    pub fn get(&self, currency: &str, quarter: Quarter) -> Option<&QuarterRates> {
        self.quarters.get(&(currency.to_owned(), quarter))
    }
}

/// A currency, year and month, and the row and column of the rate.
type RateCell = (String, (u16, u8), (u32, u32));

/// Every cell of the table.
pub(crate) fn cells(grid: &impl Grid) -> Result<Vec<RateCell>, CoreError> {
    let head = months(grid).ok_or(CoreError::MissingHeader("table of monthly rates"))?;
    let mut cells = Vec::new();
    for row in head.row + 1.. {
        let Some(currency) = currency(&text(grid, row, head.first_column - 1)) else {
            break;
        };
        for (column, month) in (head.first_column..).zip(&head.months) {
            cells.push((currency.clone(), *month, (row, column)));
        }
    }
    Ok(cells)
}

/// The table's row of months.
struct Header {
    row: u32,
    first_column: u32,
    /// Year and month, which follow each other without a gap.
    months: Vec<(u16, u8)>,
}

fn months(grid: &impl Grid) -> Option<Header> {
    let (last_row, last_column) = grid.size();
    for row in 1..=last_row.min(HEADER_ROWS) {
        // The labels are to the left of the first month.
        for first in 2..=last_column {
            let mut months: Vec<(u16, u8)> = Vec::with_capacity(12);
            for column in first..=last_column {
                let Some(month) = first_of_month(&grid.content(row, column).value) else {
                    break;
                };
                if months.last().is_some_and(|&last| next_month(last) != month) {
                    break;
                }
                months.push(month);
            }
            if months.len() >= 3 {
                return Some(Header {
                    row,
                    first_column: first,
                    months,
                });
            }
        }
    }
    None
}

fn next_month((year, month): (u16, u8)) -> (u16, u8) {
    if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    }
}

/// The year and month if the value is the first day of a month.
pub(crate) fn first_of_month(value: &Value) -> Option<(u16, u8)> {
    let Value::Number(serial) = value else {
        return None;
    };
    if !serial.is_integer() {
        return None;
    }
    // Excel counts days from 1899-12-30; 1970-01-01 is day 25569. Earlier
    // dates are of no use here.
    match date(serial.to_u32()?.checked_sub(25_569)?)? {
        (year, month, 1) => Some((year, month)),
        _ => None,
    }
}

/// The currency at the end of a label such as "Average of USD".
fn currency(label: &str) -> Option<String> {
    let (_, code) = label.rsplit_once(' ')?;
    (code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())).then(|| code.to_owned())
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;
    use crate::layout::test_support::Cells;

    // The first days of January to June 2026.
    const MONTHS: [&str; 6] = ["46023", "46054", "46082", "46113", "46143", "46174"];

    fn table() -> Cells {
        let mut head = vec!["", "Values"];
        head.extend(MONTHS);
        head.push("Grand Total");
        Cells::new(
            1,
            &[
                &["", "", "Column Labels"],
                &head,
                &[
                    "",
                    "Average of GBP",
                    "0.8",
                    "0.9",
                    "0.8",
                    "0.9",
                    "",
                    "",
                    "0.8",
                ],
                &["", "Average of USD", "1.1", "1.2", "1.1", "", "", "", "1.1"],
            ],
        )
    }

    #[test]
    fn test_rates_point_to_the_quarters_cells() -> Result<()> {
        let rates = Rates::read(&table(), "Info")?;
        let (first, second) = (
            Quarter::new(2026, 1).context("Q1")?,
            Quarter::new(2026, 2).context("Q2")?,
        );
        assert_eq!(
            rates.get("USD", first),
            Some(&QuarterRates {
                cells: "Info!$C$4:$E$4".to_owned(),
                missing: vec![],
            })
        );
        assert_eq!(
            rates.get("GBP", second),
            Some(&QuarterRates {
                cells: "Info!$F$3:$H$3".to_owned(),
                missing: vec![5, 6],
            })
        );
        assert_eq!(rates.get("PLN", first), None);
        let last_year = Quarter::new(2025, 1).context("Q1")?;
        assert_eq!(rates.get("USD", last_year), None);
        Ok(())
    }

    #[test]
    fn test_rates_quote_the_sheet_name_if_needed() -> Result<()> {
        let rates = Rates::read(&table(), "My rate's")?;
        let first = Quarter::new(2026, 1).context("Q1")?;
        assert_eq!(
            rates.get("USD", first).map(|rates| rates.cells.as_str()),
            Some("'My rate''s'!$C$4:$E$4")
        );
        Ok(())
    }

    #[test]
    fn test_rates_need_a_table() {
        assert_eq!(
            Rates::read(&Cells::new(1, &[&["Average of USD", "x"]]), "Info"),
            Err(CoreError::MissingHeader("table of monthly rates"))
        );
    }

    #[test]
    fn test_first_of_month_knows_the_calendar() {
        let month = |serial: u32| first_of_month(&Value::Number(serial.into()));
        for (serial, expected) in [
            (25_568, None),
            (25_569, Some((1970, 1))),
            (36_526, Some((2000, 1))),
            (36_586, Some((2000, 3))),
            (36_585, None),
            (45_352, Some((2024, 3))),
            (45_351, None),
            (46_023, Some((2026, 1))),
            (46_024, None),
            (46_357, Some((2026, 12))),
            (0, None),
        ] {
            assert_eq!(month(serial), expected, "{serial}");
        }
    }
}
