//! Helpers shared by the unit tests: synthetic workbooks, never real data.

use anyhow::Result;
use rust_xlsxwriter::Workbook;

use crate::Cell;

/// A text cell.
pub(crate) fn t(text: &str) -> Cell {
    Cell::Text(text.to_owned())
}

/// A number cell.
pub(crate) fn n(number: f64) -> Cell {
    Cell::Number(number)
}

/// An `.xlsx` with the given sheets, each written from `first_row` (counted
/// from 0) down, column A onwards. Empty cells are left unwritten.
pub(crate) fn xlsx(sheets: &[(&str, u32, &[Vec<Cell>])]) -> Result<Vec<u8>> {
    let mut workbook = Workbook::new();
    for &(name, first_row, rows) in sheets {
        let sheet = workbook.add_worksheet();
        sheet.set_name(name)?;
        for (row_index, row) in rows.iter().enumerate() {
            let row_number = first_row + u32::try_from(row_index)?;
            for (column_index, cell) in row.iter().enumerate() {
                let column = u16::try_from(column_index)?;
                match cell {
                    Cell::Empty => {}
                    Cell::Text(text) | Cell::Error(text) => {
                        sheet.write_string(row_number, column, text)?;
                    }
                    Cell::Number(number) => {
                        sheet.write_number(row_number, column, *number)?;
                    }
                    Cell::Bool(value) => {
                        sheet.write_boolean(row_number, column, *value)?;
                    }
                }
            }
        }
    }
    Ok(workbook.save_to_buffer()?)
}

/// Runs an `anyhow` property body, reporting its failure as a proptest failure.
pub(crate) fn property(body: Result<()>) -> Result<(), proptest::test_runner::TestCaseError> {
    body.map_err(|error| proptest::test_runner::TestCaseError::fail(format!("{error:#}")))
}
