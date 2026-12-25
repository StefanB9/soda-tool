//! Adds the cells and rows that the sheet does not have yet.

use super::{Patcher, Row, render};
use crate::cell::CellValue;

impl Patcher<'_> {
    pub(super) fn insert_rows(&mut self, before: u32, at: usize) {
        let rows = self.rows_before(before);
        self.output.insert(at, &rows);
    }

    /// New rows for the pending edits above row `before`.
    pub(super) fn rows_before(&mut self, before: u32) -> String {
        let mut rows = String::new();
        while let Some(cell) = self.next_edit().filter(|cell| cell.row() < before) {
            let mut row = Row {
                number: cell.row(),
                style: None,
                last_column: 0,
            };
            let cells = self.cells_before(&mut row, u32::MAX);
            if !cells.is_empty() {
                rows.push_str(&render::row(&self.prefix, row.number, &cells));
            }
        }
        rows
    }

    /// New cells for the pending edits in `row` left of column `before`.
    pub(super) fn cells_before(&mut self, row: &mut Row, before: u32) -> String {
        let mut cells = String::new();
        while let Some((&cell, value)) = self
            .pending
            .next_if(|(cell, _)| cell.row() == row.number && cell.column() < before)
        {
            // A missing cell has nothing to clear.
            if *value != CellValue::Empty {
                let style = row.style.as_deref().or_else(|| {
                    self.column_styles
                        .iter()
                        .find(|(columns, _)| columns.contains(&cell.column()))
                        .map(|(_, style)| style.as_str())
                });
                cells.push_str(&render::cell(&self.prefix, cell, style, value));
            }
        }
        cells
    }
}
