//! Rows of the workbook that a new contract replaces or does not have.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use rusqlite::params;
use soda_core::PlannedChange;

use crate::{
    Store,
    entries::{forget_row, insert_changes},
};

const READ: &str = "cannot read the replaced rows";
const SAVE: &str = "cannot remember the replaced rows";

impl Store {
    pub(crate) fn replaced_rows(&self, year: u16) -> Result<BTreeMap<String, String>> {
        let mut statement = self
            .connection
            .prepare("SELECT condition, ticket FROM replaced_row WHERE year = ?1")
            .context(READ)?;
        statement
            .query_map([year], |row| Ok((row.get(0)?, row.get(1)?)))
            .context(READ)?
            .collect::<Result<_, _>>()
            .context(READ)
    }

    pub(crate) fn dropped_rows(&self, year: u16) -> Result<BTreeSet<String>> {
        let mut statement = self
            .connection
            .prepare("SELECT condition FROM dropped_row WHERE year = ?1")
            .context(READ)?;
        statement
            .query_map([year], |row| row.get(0))
            .context(READ)?
            .collect::<Result<_, _>>()
            .context(READ)
    }

    /// Remembers the rows that the drafts of a ticket replace, with the cells
    /// that change.
    pub fn save_replaced_rows(
        &mut self,
        year: u16,
        ids: &[String],
        ticket: &str,
        changes: &[PlannedChange],
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for id in ids {
            transaction
                .execute(
                    "INSERT OR REPLACE INTO replaced_row VALUES (?1, ?2, ?3)",
                    params![year, id, ticket],
                )
                .context(SAVE)?;
        }
        insert_changes(&transaction, year, changes)?;
        transaction.commit().context(SAVE)
    }

    /// Forgets rows that count again or are gone.
    pub fn forget_replaced_rows(&mut self, year: u16, ids: &[String]) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for id in ids {
            transaction
                .execute(
                    "DELETE FROM replaced_row WHERE year = ?1 AND condition = ?2",
                    params![year, id],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Remembers what happens to rows that a new contract does not have: some
    /// are deleted, others get changes.
    pub fn save_dropped_rows(
        &mut self,
        year: u16,
        ids: &[String],
        changes: &[PlannedChange],
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for id in ids {
            forget_row(&transaction, year, id)?;
            transaction
                .execute("INSERT INTO dropped_row VALUES (?1, ?2)", params![year, id])
                .context(SAVE)?;
        }
        insert_changes(&transaction, year, changes)?;
        transaction.commit().context(SAVE)
    }

    /// Forgets rows that do not have to be deleted any more.
    pub fn forget_dropped_rows(&mut self, year: u16, ids: &[String]) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for id in ids {
            transaction
                .execute(
                    "DELETE FROM dropped_row WHERE year = ?1 AND condition = ?2",
                    params![year, id],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }
}

#[cfg(test)]
mod tests {
    use soda_core::{EntryCell, SignedDraft, Signing};

    use super::*;

    fn change(id: &str, text: &str) -> PlannedChange {
        PlannedChange {
            id: id.to_owned(),
            header: "a".to_owned(),
            new: EntryCell::Text(text.to_owned()),
        }
    }

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn test_replaced_rows_are_kept_with_their_ticket() -> Result<()> {
        let mut store = Store::in_memory()?;
        let changes = [change("W-1", "improbable"), change("W-2", "improbable")];
        store.save_replaced_rows(2026, &ids(&["W-1", "W-2"]), "ABC-1", &changes)?;
        store.save_replaced_rows(2026, &ids(&["W-2"]), "ABC-2", &[])?;
        let saved = store.entries(2026)?;
        assert_eq!(saved.changes, changes);
        let expected = [("W-1", "ABC-1"), ("W-2", "ABC-2")];
        let expected = expected.map(|(id, ticket)| (id.to_owned(), ticket.to_owned()));
        assert_eq!(saved.replaced, BTreeMap::from(expected));
        store.forget_replaced_rows(2026, &ids(&["W-1"]))?;
        assert_eq!(store.entries(2026)?.replaced.len(), 1);
        Ok(())
    }

    #[test]
    fn test_dropped_rows_lose_their_changes() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.save_entry_changes(2026, &[change("W-1", "improbable")])?;
        store.save_dropped_rows(2026, &ids(&["W-1"]), &[change("W-2", "old")])?;
        store.save_dropped_rows(2026, &ids(&["W-1"]), &[])?;
        let saved = store.entries(2026)?;
        assert_eq!(saved.dropped, BTreeSet::from(["W-1".to_owned()]));
        assert_eq!(saved.changes, [change("W-2", "old")]);
        store.forget_dropped_rows(2026, &ids(&["W-1"]))?;
        assert_eq!(store.entries(2026)?.dropped, BTreeSet::new());
        Ok(())
    }

    #[test]
    fn test_a_draft_with_an_old_number_ends_what_the_old_row_gets() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.save_entry_changes(2026, &[change("W-1", "improbable"), change("W-2", "old")])?;
        store.save_dropped_rows(2026, &ids(&["W-1"]), &[])?;
        store.save_entry_changes(2026, &[change("W-1", "improbable")])?;
        let signed = SignedDraft {
            draft: "T-1".to_owned(),
            signing: Signing::Keeps("W-1".to_owned()),
        };
        store.save_signed_draft(2026, &signed, &[change("T-1", "certain")])?;
        let saved = store.entries(2026)?;
        assert_eq!(saved.dropped, BTreeSet::new());
        assert_eq!(
            saved.changes,
            [change("W-2", "old"), change("T-1", "certain")]
        );
        store.finish_signed_draft(2026, &signed)?;
        let saved = store.entries(2026)?;
        assert_eq!(
            saved.changes,
            [change("W-2", "old"), change("W-1", "certain")]
        );
        Ok(())
    }
}
