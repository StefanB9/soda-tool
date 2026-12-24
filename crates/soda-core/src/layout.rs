//! Finds the autoshipment rows in the sheet with the manual figures.

use rust_decimal::Decimal;

use crate::{
    amount::AmountFormula,
    error::CoreError,
    row::{AutoshipRow, Figure, RowKey},
};

/// What a cell shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Value {
    /// Nothing.
    #[default]
    Empty,
    /// A number or date.
    Number(Decimal),
    /// A text.
    Text(String),
    /// An error such as `#DIV/0!`.
    Error(String),
    /// True or false.
    Other,
}

/// A cell's formula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Formula {
    /// A formula of this cell alone, without the leading "=".
    Own(String),
    /// A formula shared with other cells.
    Shared,
}

/// A cell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Content {
    /// What it shows.
    pub value: Value,
    /// Its formula.
    pub formula: Option<Formula>,
}

/// A sheet's cells. Rows and columns are counted from 1.
pub trait Grid {
    /// A cell's content.
    fn content(&self, row: u32, column: u32) -> Content;
    /// The last row and column in use.
    fn size(&self) -> (u32, u32);
}

/// The autoshipment rows of a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoshipRows {
    /// The column of the first quarter; the others follow it.
    pub first_quarter_column: u32,
    /// The rows, from top to bottom.
    pub rows: Vec<AutoshipRow>,
}

/// The rows searched for headers.
pub(crate) const HEADER_ROWS: u32 = 20;

/// A cell's text without outer spaces; "" if it shows something else.
pub(crate) fn text(grid: &impl Grid, row: u32, column: u32) -> String {
    match grid.content(row, column).value {
        Value::Text(text) => text.trim().to_owned(),
        Value::Number(number) => number.normalize().to_string(),
        Value::Empty | Value::Error(_) | Value::Other => String::new(),
    }
}

/// The cell with "Q1" that "Q2" to "Q4" follow.
pub(crate) fn quarter_header(grid: &impl Grid) -> Result<(u32, u32), CoreError> {
    let (last_row, last_column) = grid.size();
    (1..=last_row.min(HEADER_ROWS))
        .flat_map(|row| (1..=last_column).map(move |column| (row, column)))
        .find(|&(row, column)| {
            (column..)
                .zip(["Q1", "Q2", "Q3", "Q4"])
                .all(|(column, quarter)| text(grid, row, column) == quarter)
        })
        .ok_or(CoreError::MissingHeader("row with Q1 to Q4"))
}

/// Reads every row whose description names an autoshipment.
pub fn read_rows(grid: &impl Grid) -> Result<AutoshipRows, CoreError> {
    let (last_row, last_column) = grid.size();
    let (head, first_quarter_column) = quarter_header(grid)?;
    let find = |header: &str, name| {
        (1..=last_column)
            .find(|&column| text(grid, head, column).eq_ignore_ascii_case(header))
            .ok_or(CoreError::MissingHeader(name))
    };
    let supplier_id = find("S_ID", "column \"S_ID\"")?;
    let supplier = find("Supplier", "column \"Supplier\"")?;
    let description = find("Description", "column \"Description\"")?;
    let currency = find("currency", "column \"currency\"")?;
    let rows = (head + 1..=last_row)
        .filter_map(|row| {
            let description = text(grid, row, description);
            description
                .to_lowercase()
                .contains("autoship")
                .then(|| AutoshipRow {
                    row,
                    key: RowKey {
                        supplier_id: text(grid, row, supplier_id),
                        description,
                    },
                    supplier: text(grid, row, supplier),
                    currency: text(grid, row, currency),
                    figures: [0, 1, 2, 3]
                        .map(|quarter| figure(grid.content(row, first_quarter_column + quarter))),
                })
        })
        .collect();
    Ok(AutoshipRows {
        first_quarter_column,
        rows,
    })
}

/// A quarter's cell.
fn figure(content: Content) -> Figure {
    match (content.formula, content.value) {
        (Some(Formula::Own(text)), _) => {
            AmountFormula::parse(&text).map_or(Figure::Protected, Figure::Amount)
        }
        (None, Value::Empty) => Figure::Empty,
        (None, Value::Number(number)) => Figure::Number(number),
        (None, Value::Text(text)) if text.trim().is_empty() => Figure::Empty,
        (Some(Formula::Shared), _) | (None, Value::Text(_) | Value::Error(_) | Value::Other) => {
            Figure::Protected
        }
    }
}

/// Builds sheets for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::BTreeMap;

    use super::*;

    /// Cells by row and column.
    #[derive(Default)]
    pub(crate) struct Cells(pub(crate) BTreeMap<(u32, u32), Content>);

    impl Cells {
        /// A sheet from texts; "" is empty, a number is a number, "=" starts
        /// a formula.
        pub(crate) fn new(first_row: u32, rows: &[&[&str]]) -> Self {
            let mut cells = Self::default();
            for (row, line) in (first_row..).zip(rows) {
                for (column, text) in (1..).zip(*line) {
                    let mut content = Content::default();
                    if let Some(formula) = text.strip_prefix('=') {
                        content.formula = Some(Formula::Own(formula.to_owned()));
                        content.value = Value::Number(1.into());
                    } else if text.starts_with('#') && !text.contains(char::is_lowercase) {
                        content.value = Value::Error((*text).to_owned());
                    } else if let Ok(number) = text.parse() {
                        content.value = Value::Number(number);
                    } else if !text.is_empty() {
                        content.value = Value::Text((*text).to_owned());
                    }
                    cells.0.insert((row, column), content);
                }
            }
            cells
        }
    }

    impl Grid for Cells {
        fn content(&self, row: u32, column: u32) -> Content {
            self.0.get(&(row, column)).cloned().unwrap_or_default()
        }

        fn size(&self) -> (u32, u32) {
            self.0.keys().fold((0, 0), |(r, c), (row, column)| {
                (r.max(*row), c.max(*column))
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::{test_support::Cells, *};

    const HEAD: &[&str] = &[
        "Match",
        "S_ID",
        "Supplier",
        "Description",
        "Q1",
        "Q2",
        "Q3",
        "Q4",
        "currency",
    ];

    #[test]
    fn test_read_rows_finds_columns_by_their_headers() -> Result<()> {
        let mut cells = Cells::new(
            6,
            &[
                HEAD,
                &[
                    "",
                    "12",
                    "Acme ",
                    "Autoship - Sales Price",
                    "5",
                    "",
                    "=2*A1",
                    "n/a",
                    "EUR",
                ],
                &["", "12", "Acme", "Total", "5", "", "", "", "EUR"],
                &[
                    "",
                    "13",
                    "Bolt",
                    "USD - AUTOSHIP List Price",
                    "=2*(A1)",
                    "",
                    "",
                    "",
                    "USD",
                ],
            ],
        );
        let shared = Content {
            value: Value::Number(1.into()),
            formula: Some(Formula::Shared),
        };
        cells.0.insert((9, 7), shared);
        let found = read_rows(&cells)?;
        assert_eq!(found.first_quarter_column, 5);
        assert_eq!(found.rows.len(), 2, "only autoshipment rows");
        let first = found.rows.first().context("no row")?;
        assert_eq!((first.row, first.supplier.as_str()), (7, "Acme"));
        assert_eq!(first.key.supplier_id, "12");
        assert_eq!(first.currency, "EUR");
        assert_eq!(
            first.figures,
            [
                Figure::Number(5.into()),
                Figure::Empty,
                Figure::Protected,
                Figure::Protected
            ]
        );
        let second = found.rows.get(1).context("no second row")?;
        assert_eq!(second.row, 9);
        assert!(matches!(second.figures[0], Figure::Amount(_)));
        assert_eq!(second.figures[2], Figure::Protected);
        Ok(())
    }

    #[test]
    fn test_read_rows_names_the_missing_header() {
        let error = |head: &[&str]| read_rows(&Cells::new(1, &[head])).err();
        assert_eq!(
            error(&["Q1", "Q2", "Q4", "Q3"]),
            Some(CoreError::MissingHeader("row with Q1 to Q4"))
        );
        assert_eq!(
            error(&["Q1", "Q2", "Q3", "Q4", "Supplier", "Description", "S_ID"]),
            Some(CoreError::MissingHeader("column \"currency\""))
        );
    }
}
