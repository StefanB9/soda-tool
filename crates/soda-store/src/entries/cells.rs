//! Cells in the database.

use anyhow::{Context, Result};
use rusqlite::{Transaction, params};
use soda_core::{EntryCell, EntrySheet, WrittenCell};

use super::{READ, SAVE};
use crate::{Store, StoreError};

/// A cell's kind and text.
pub(super) fn cell_texts(cell: &EntryCell) -> (&'static str, String) {
    match cell {
        EntryCell::Empty => ("empty", String::new()),
        EntryCell::Number(number) => ("number", number.to_string()),
        EntryCell::Share(share) => ("share", share.to_string()),
        EntryCell::Text(text) | EntryCell::Link { text, .. } => ("text", text.clone()),
        EntryCell::Day(day) => ("day", day.to_string()),
    }
}

/// The cell of a kind and a text.
pub(super) fn read_cell(kind: &str, value: String) -> Result<EntryCell> {
    let bad = || StoreError::BadAmount(value.clone());
    Ok(match kind {
        "empty" => EntryCell::Empty,
        "number" => EntryCell::Number(value.parse().map_err(|_| bad())?),
        "share" => EntryCell::Share(value.parse().map_err(|_| bad())?),
        "day" => EntryCell::Day(value.parse().map_err(|_| bad())?),
        _ => EntryCell::Text(value),
    })
}

/// Forgets what was written for a condition.
pub(super) fn forget_cells(transaction: &Transaction<'_>, id: i64) -> Result<()> {
    transaction
        .execute("DELETE FROM entry_cell WHERE entry = ?1", [id])
        .context(SAVE)?;
    Ok(())
}

/// Remembers what was written for a condition.
pub(super) fn insert_cells(
    transaction: &Transaction<'_>,
    id: i64,
    cells: &[WrittenCell],
) -> Result<()> {
    for cell in cells {
        let is_figure = cell.sheet == EntrySheet::Figures;
        let (kind, value) = cell_texts(&cell.new);
        let (old_kind, old_value) = cell_texts(&cell.old);
        transaction
            .execute(
                "INSERT OR REPLACE INTO entry_cell VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, is_figure, cell.header, kind, value, old_kind, old_value],
            )
            .context(SAVE)?;
    }
    Ok(())
}

impl Store {
    pub(super) fn written_cells(&self, entry: i64) -> Result<Vec<WrittenCell>> {
        self.connection
            .prepare(
                "SELECT sheet, header, kind, value, old_kind, old_value FROM entry_cell
                 WHERE entry = ?1 ORDER BY rowid",
            )
            .context(READ)?
            .query_and_then([entry], |row| {
                let is_figure: bool = row.get(0)?;
                let (kind, old): (String, String) = (row.get(2)?, row.get(4)?);
                Ok(WrittenCell {
                    sheet: if is_figure {
                        EntrySheet::Figures
                    } else {
                        EntrySheet::Conditions
                    },
                    header: row.get(1)?,
                    new: read_cell(&kind, row.get(3)?)?,
                    old: read_cell(&old, row.get(5)?)?,
                })
            })
            .context(READ)?
            .collect::<Result<_>>()
            .context(READ)
    }
}
