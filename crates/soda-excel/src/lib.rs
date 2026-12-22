//! Changes chosen cells of an Excel workbook and leaves everything else in
//! the file as it is: pivot tables, macros, queries and formatting.
//!
//! The crate works on bytes; only [`save_new`] touches the file system.

mod cell;
mod compare;
mod error;
mod package;
mod relationships;
mod save;
mod sheet;
mod workbook;
mod xml;

pub use crate::{
    cell::{CellRef, CellValue},
    compare::{PartDifference, differing_parts},
    error::ExcelError,
    save::save_new,
    workbook::{Change, Workbook},
};
