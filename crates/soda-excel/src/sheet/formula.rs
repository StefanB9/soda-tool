//! Protects the sheet's formulas: only one that was named exactly may be
//! replaced.

use anyhow::Result;
use quick_xml::events::BytesStart;

use super::Patcher;
use crate::{
    cell::{CellRef, CellValue},
    error::ExcelError,
    xml::{Tag, attribute, content, damaged},
};

/// The formula of the cell being read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Formula {
    None,
    /// It belongs to this cell alone; its text starts here.
    Own(usize),
    /// It belongs to this cell alone and was the one to replace.
    Expected,
    /// It must stay.
    Protected,
}

impl Patcher<'_> {
    pub(super) fn formula(&mut self, tag: &BytesStart<'_>, ending: Tag, end: usize) -> Result<()> {
        let kind = attribute(tag, "t")?;
        let own = ending == Tag::Open && kind.as_deref().is_none_or(|kind| kind == "normal");
        if let Some(cell) = &mut self.cell {
            cell.formula = if own {
                Formula::Own(end)
            } else {
                Formula::Protected
            };
        }
        if matches!(kind.as_deref(), Some("array" | "dataTable"))
            && let Some(range) = attribute(tag, "ref")?
        {
            self.filled.push(range.parse().map_err(damaged)?);
        }
        Ok(())
    }

    /// Compares the formula that ends at `end` with the one to replace.
    pub(super) fn end_formula(&mut self, end: usize) -> Result<()> {
        if let Some(cell) = &mut self.cell
            && let Formula::Own(start) = cell.formula
            && let Some(CellValue::Formula {
                replaces: Some(old),
                ..
            }) = self.edits.get(&cell.at)
            && content(self.output.xml, start..end)? == *old
        {
            cell.formula = Formula::Expected;
        }
        Ok(())
    }

    pub(super) fn check_replaced(&self) -> Result<(), ExcelError> {
        for (cell, value) in self.edits {
            if matches!(
                value,
                CellValue::Formula {
                    replaces: Some(_),
                    ..
                }
            ) && !self.replaced.contains(cell)
            {
                return Err(ExcelError::NoFormula {
                    sheet: self.sheet.to_owned(),
                    cell: *cell,
                });
            }
        }
        Ok(())
    }

    pub(super) fn check_filled_ranges(&self) -> Result<(), ExcelError> {
        for &cell in self.edits.keys() {
            if self.filled.iter().any(|range| range.contains(cell)) {
                return Err(self.formula_error(cell));
            }
        }
        Ok(())
    }

    pub(super) fn formula_error(&self, cell: CellRef) -> ExcelError {
        ExcelError::Formula {
            sheet: self.sheet.to_owned(),
            cell,
        }
    }
}
