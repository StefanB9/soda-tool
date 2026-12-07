//! Turns BI workbook exports into typed rows. Reads bytes, never files.

mod cell;
mod crosstab;
mod error;
mod header;
mod profile;
mod reader;
mod workbook;

#[cfg(test)]
mod test_support;

pub use cell::{Cell, CellProblem};
pub use error::{ImportError, RowProblem};
pub use profile::{
    ArticleRow, CorrectionRow, MappingRow, PurchaseRow, RateRow, SalesRow, articles, corrections,
    mapping, purchases, rates, sales,
};
pub use workbook::{Sheet, read_sheet, sheet_names, visible_sheet_names};
