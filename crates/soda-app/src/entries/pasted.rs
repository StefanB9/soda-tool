//! New conditions that the workbook has, as they were written or not.

use anyhow::Result;
use soda_core::{Pasted, PastedCell};
use soda_store::{SavedEntry, Store};

use super::EntryList;

impl EntryList {
    /// Remembers the new conditions that the workbook has as they were written.
    pub(super) fn finish_pasted(&mut self, store: &mut Store) -> Result<()> {
        let entries = self.saved.entries.iter();
        let done = entries.filter(|entry| !entry.done && !entry.cells.is_empty());
        let done = done.filter(|entry| self.pasted(entry) == Some(Pasted::Same));
        let done: Vec<i64> = done.map(|entry| entry.id).collect();
        for id in &done {
            store.finish_entry(*id)?;
        }
        if !done.is_empty() {
            self.saved = store.entries(self.year())?;
        }
        Ok(())
    }

    pub(super) fn pasted(&self, entry: &SavedEntry) -> Option<Pasted> {
        let book = self.book.as_ref().ok()?;
        Some(book.pasted(&entry.draft, &entry.cells))
    }

    /// The cells of a new condition that the workbook has in another way than
    /// they were written.
    pub(crate) fn differences(&self, entry: &SavedEntry) -> Vec<PastedCell> {
        match self.pasted(entry) {
            Some(Pasted::Differs(cells)) if !entry.done && entry.written.is_some() => cells,
            _ => Vec::new(),
        }
    }
}
