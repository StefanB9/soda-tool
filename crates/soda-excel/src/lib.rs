//! Reads an Excel workbook's cells, changes chosen ones and leaves everything
//! else in the file as it is: pivot tables, macros, queries and formatting.
//!
//! The crate works on bytes; only [`save_new`] touches the file system.

mod cell;
mod compare;
mod error;
mod package;
mod queries;
mod read;
mod relationships;
mod save;
mod sheet;
mod workbook;
mod xml;

pub use crate::{
    cell::{CellRef, CellValue, StoredCell, StoredFormula, StoredValue},
    compare::{PartDifference, differing_parts},
    error::ExcelError,
    read::Cells,
    save::save_new,
    workbook::{Change, Workbook},
};
