//! Turns BI workbook exports into typed rows. Reads bytes, never files.

mod cell;
mod error;
mod workbook;

#[cfg(test)]
mod test_support;

pub use cell::{Cell, CellProblem};
pub use error::{ImportError, RowProblem};
pub use workbook::{Sheet, read_sheet, sheet_names};
