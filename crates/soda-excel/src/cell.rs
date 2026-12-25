//! Cell references, ranges and values.

use std::{fmt, str::FromStr};

use rust_decimal::Decimal;

use crate::error::ExcelError;

const MAX_ROW: u32 = 1_048_576;
const MAX_COLUMN: u32 = 16_384;

/// A cell's position. Ordered by row, then column, as in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellRef {
    row: u32,
    column: u32,
}

impl CellRef {
    /// The cell at a row and column, both counted from 1.
    pub fn new(row: u32, column: u32) -> Result<Self, ExcelError> {
        if (1..=MAX_ROW).contains(&row) && (1..=MAX_COLUMN).contains(&column) {
            Ok(Self { row, column })
        } else {
            Err(ExcelError::InvalidCell(format!("R{row}C{column}")))
        }
    }

    /// The row, counted from 1.
    pub fn row(self) -> u32 {
        self.row
    }

    /// The column, counted from 1.
    pub fn column(self) -> u32 {
        self.column
    }
}

impl FromStr for CellRef {
    type Err = ExcelError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        parse(text).ok_or_else(|| ExcelError::InvalidCell(text.to_owned()))
    }
}

/// Reads capital letters followed by digits, inside the grid.
fn parse(text: &str) -> Option<CellRef> {
    let digits = text.find(|c: char| !c.is_ascii_uppercase())?;
    let (letters, row) = text.split_at(digits);
    if letters.is_empty() || !row.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let column = letters.bytes().try_fold(0_u32, |column, letter| {
        column
            .checked_mul(26)?
            .checked_add(u32::from(letter - b'A') + 1)
    })?;
    CellRef::new(row.parse().ok()?, column).ok()
}

impl fmt::Display for CellRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Three letters reach past the last column.
        let mut letters = ['A'; 3];
        let mut used = 0;
        let mut rest = self.column;
        for slot in letters.iter_mut().rev() {
            if rest == 0 {
                break;
            }
            *slot = char::from_u32(u32::from('A') + (rest - 1) % 26).unwrap_or('A');
            rest = (rest - 1) / 26;
            used += 1;
        }
        for letter in letters.iter().skip(letters.len() - used) {
            write!(f, "{letter}")?;
        }
        write!(f, "{}", self.row)
    }
}

/// A rectangle of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CellRange {
    first: CellRef,
    last: CellRef,
}

impl CellRange {
    pub(crate) fn contains(self, cell: CellRef) -> bool {
        (self.first.row..=self.last.row).contains(&cell.row)
            && (self.first.column..=self.last.column).contains(&cell.column)
    }

    /// The smallest range that also covers `cell`.
    pub(crate) fn including(self, cell: CellRef) -> Self {
        Self {
            first: CellRef {
                row: self.first.row.min(cell.row),
                column: self.first.column.min(cell.column),
            },
            last: CellRef {
                row: self.last.row.max(cell.row),
                column: self.last.column.max(cell.column),
            },
        }
    }
}

impl FromStr for CellRange {
    type Err = ExcelError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (first, last) = text.split_once(':').unwrap_or((text, text));
        Ok(Self {
            first: first.parse()?,
            last: last.parse()?,
        })
    }
}

impl fmt::Display for CellRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.first, self.last)
    }
}

/// What to put into a cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellValue {
    /// A number.
    Number(Decimal),
    /// A text.
    Text(String),
    /// A formula. Excel works out its result when it opens the file.
    Formula {
        /// The formula in English notation, without the leading "=".
        text: String,
        /// The formula the cell holds now, exactly as read. It is replaced
        /// only if it is still the same and belongs to this cell alone;
        /// `None` for a cell without a formula.
        replaces: Option<String>,
    },
    /// Nothing: the cell keeps only its formatting.
    Empty,
}

/// What a cell shows, as Excel last saved it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredValue {
    /// A number, a date or a time.
    Number(Decimal),
    /// A text.
    Text(String),
    /// True or false.
    Bool(bool),
    /// An error such as `#DIV/0!`, or a number too large to work with.
    Error(String),
}

/// A cell's formula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredFormula {
    /// A formula of this cell alone, without the leading "=".
    Own(String),
    /// A formula shared with other cells, an array formula or a data table.
    Shared,
}

/// A cell as read from the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredCell {
    /// The value; for a formula, its result when the file was last saved.
    pub value: Option<StoredValue>,
    /// The formula behind the value.
    pub formula: Option<StoredFormula>,
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn test_cell_ref_reads_columns_of_any_length() -> Result<()> {
        for (text, row, column) in [
            ("A1", 1, 1),
            ("Z9", 9, 26),
            ("AA10", 10, 27),
            ("PW1326", 1326, 439),
            ("XFD1048576", 1_048_576, 16_384),
        ] {
            assert_eq!(text.parse::<CellRef>()?, CellRef::new(row, column)?);
        }
        Ok(())
    }

    #[test]
    fn test_cell_ref_rejects_what_is_not_a_cell() {
        for text in [
            "",
            "7",
            "H",
            "7H",
            "H0",
            "H-1",
            "H+1",
            "h7",
            "$H$7",
            "H7 ",
            "XFE1",
            "A1048577",
            "ZZZZZZZZZZ1",
            "A99999999999",
            "Ä1",
        ] {
            assert_eq!(
                text.parse::<CellRef>(),
                Err(ExcelError::InvalidCell(text.to_owned()))
            );
        }
        assert!(CellRef::new(0, 1).is_err());
        assert!(CellRef::new(1, 16_385).is_err());
    }

    #[test]
    fn test_cell_ref_orders_by_row_first() -> Result<()> {
        assert!("Z1".parse::<CellRef>()? < "A2".parse()?);
        assert!("B2".parse::<CellRef>()? < "AA2".parse()?);
        Ok(())
    }

    #[test]
    fn test_cell_range_contains_its_edges_only() -> Result<()> {
        let range: CellRange = "B2:C4".parse()?;
        for inside in ["B2", "C4", "B3"] {
            assert!(range.contains(inside.parse()?), "{inside}");
        }
        for outside in ["A2", "D4", "B1", "C5"] {
            assert!(!range.contains(outside.parse()?), "{outside}");
        }
        Ok(())
    }

    #[test]
    fn test_cell_range_reads_a_single_cell() -> Result<()> {
        assert_eq!("B2".parse::<CellRange>()?, "B2:B2".parse()?);
        assert!("B2:".parse::<CellRange>().is_err());
        Ok(())
    }

    #[test]
    fn test_cell_range_grows_in_every_direction() -> Result<()> {
        let range: CellRange = "B2:C4".parse()?;
        assert_eq!(range.including("C3".parse()?), range);
        assert_eq!(range.including("A9".parse()?).to_string(), "A2:C9");
        assert_eq!(range.including("F1".parse()?).to_string(), "B1:F4");
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_cell_ref_reads_back_what_it_shows(
            row in 1..=MAX_ROW,
            column in 1..=MAX_COLUMN,
        ) {
            let cell = CellRef::new(row, column)?;
            prop_assert_eq!(cell.to_string().parse::<CellRef>(), Ok(cell));
        }
    }
}
