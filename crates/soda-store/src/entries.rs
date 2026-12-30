//! New conditions until they are in the workbook.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use soda_core::{EntryCell, EntryDraft, EntryField, PlannedChange, SignedDraft, Signing};

use crate::{Store, StoreError};

const READ: &str = "cannot read the new conditions";
const SAVE: &str = "cannot remember the new condition";

/// A new condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedEntry {
    /// Its position in the database.
    pub id: i64,
    /// The contract's condition it is for; "" if none.
    pub origin: String,
    /// What was filled in.
    pub draft: EntryDraft,
    /// True if the user checked it.
    pub confirmed: bool,
    /// The file it was written to and the day, counted from 1970-01-01.
    pub written: Option<(String, u32)>,
}

/// What still has to get into the workbook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedEntries {
    /// The new conditions, oldest first.
    pub entries: Vec<SavedEntry>,
    /// The cells to change.
    pub changes: Vec<PlannedChange>,
    /// The numbers that were given to conditions no longer listed.
    pub given: BTreeSet<String>,
    /// The drafts of the workbook that were signed.
    pub signed: Vec<SignedDraft>,
    /// The rows that drafts replace, with the drafts' tickets.
    pub replaced: BTreeMap<String, String>,
    /// The rows to delete, because a new contract does not have them.
    pub dropped: BTreeSet<String>,
}

/// A cell's kind and text.
fn cell_texts(cell: &EntryCell) -> (&'static str, String) {
    match cell {
        EntryCell::Empty => ("empty", String::new()),
        EntryCell::Number(number) => ("number", number.to_string()),
        EntryCell::Share(share) => ("share", share.to_string()),
        EntryCell::Text(text) | EntryCell::Link { text, .. } => ("text", text.clone()),
        EntryCell::Day(day) => ("day", day.to_string()),
    }
}

fn read_change(row: &Row<'_>) -> Result<PlannedChange> {
    let (kind, value): (String, String) = (row.get(2)?, row.get(3)?);
    let bad = || StoreError::BadAmount(value.clone());
    let new = match kind.as_str() {
        "empty" => EntryCell::Empty,
        "number" => EntryCell::Number(value.parse().map_err(|_| bad())?),
        "share" => EntryCell::Share(value.parse().map_err(|_| bad())?),
        "day" => EntryCell::Day(value.parse().map_err(|_| bad())?),
        _ => EntryCell::Text(value),
    };
    Ok(PlannedChange {
        id: row.get(0)?,
        header: row.get(1)?,
        new,
    })
}

pub(crate) fn insert_changes(
    transaction: &Transaction<'_>,
    changes: &[PlannedChange],
) -> Result<()> {
    for change in changes {
        let (kind, value) = cell_texts(&change.new);
        transaction
            .execute(
                "INSERT OR REPLACE INTO entry_change (condition, header, kind, value)
                 VALUES (?1, ?2, ?3, ?4)",
                params![change.id, change.header, kind, value],
            )
            .context(SAVE)?;
    }
    Ok(())
}

/// Forgets what was to change in a row.
pub(crate) fn forget_row(transaction: &Transaction<'_>, id: &str) -> Result<()> {
    for table in ["entry_change", "dropped_row"] {
        transaction
            .execute(&format!("DELETE FROM {table} WHERE condition = ?1"), [id])
            .context(SAVE)?;
    }
    Ok(())
}

impl Store {
    /// Everything that still has to get into the workbook.
    pub fn entries(&self) -> Result<SavedEntries> {
        let mut saved = SavedEntries::default();
        let mut statement = self
            .connection
            .prepare("SELECT id, origin, confirmed, file, day FROM entry ORDER BY id")
            .context(READ)?;
        let entries = statement.query_and_then([], |row| {
            let file: Option<String> = row.get(3)?;
            let day: Option<u32> = row.get(4)?;
            anyhow::Ok(SavedEntry {
                id: row.get(0)?,
                origin: row.get(1)?,
                draft: EntryDraft::default(),
                confirmed: row.get(2)?,
                written: file.zip(day),
            })
        });
        saved.entries = entries
            .context(READ)?
            .collect::<Result<_>>()
            .context(READ)?;
        let mut statement = self
            .connection
            .prepare("SELECT field, value FROM entry_field WHERE entry = ?1")
            .context(READ)?;
        for entry in &mut saved.entries {
            let mut rows = statement.query([entry.id]).context(READ)?;
            while let Some(row) = rows.next().context(READ)? {
                let (field, value): (String, String) = (row.get(0)?, row.get(1)?);
                let field = EntryField::from_code(&field);
                let field = field.with_context(|| format!("{READ}: an unknown field"))?;
                entry.draft.set(field, &value);
            }
        }
        let mut statement = self
            .connection
            .prepare("SELECT condition, header, kind, value FROM entry_change ORDER BY rowid")
            .context(READ)?;
        saved.changes = statement
            .query_and_then([], read_change)
            .context(READ)?
            .collect::<Result<_>>()
            .context(READ)?;
        let mut statement = self
            .connection
            .prepare("SELECT number FROM given_number")
            .context(READ)?;
        saved.given = statement
            .query_map([], |row| row.get(0))
            .context(READ)?
            .collect::<Result<_, _>>()
            .context(READ)?;
        saved.signed = self.signed_drafts()?;
        saved.replaced = self.replaced_rows()?;
        saved.dropped = self.dropped_rows()?;
        Ok(saved)
    }

    fn signed_drafts(&self) -> Result<Vec<SignedDraft>> {
        self.connection
            .prepare("SELECT draft, keeps, number, replaces FROM signed_draft ORDER BY rowid")
            .context(READ)?
            .query_map([], |row| {
                let signing = match (row.get(1)?, row.get(2)?) {
                    (Some(id), _) => Signing::Keeps(id),
                    (None, Some(number)) => Signing::Becomes {
                        number,
                        replaces: row.get(3)?,
                    },
                    (None, None) => Signing::Cancelled,
                };
                Ok(SignedDraft {
                    draft: row.get(0)?,
                    signing,
                })
            })
            .context(READ)?
            .collect::<Result<_, _>>()
            .context(READ)
    }

    /// Remembers that a draft was signed, with the cells that change.
    pub fn save_signed_draft(
        &mut self,
        signed: &SignedDraft,
        changes: &[PlannedChange],
    ) -> Result<()> {
        let (keeps, number, replaces) = match &signed.signing {
            Signing::Keeps(id) => (Some(id), None, None),
            Signing::Becomes { number, replaces } => (None, Some(number), replaces.as_ref()),
            Signing::Cancelled => (None, None, None),
        };
        let transaction = self.connection.transaction().context(SAVE)?;
        transaction
            .execute(
                "INSERT OR REPLACE INTO signed_draft VALUES (?1, ?2, ?3, ?4)",
                params![signed.draft, keeps, number, replaces],
            )
            .context(SAVE)?;
        if let Some(id) = keeps {
            // Its row is deleted, and the draft's row gets the number.
            forget_row(&transaction, id)?;
        }
        insert_changes(&transaction, changes)?;
        transaction.commit().context(SAVE)
    }

    /// Forgets that a draft was signed, together with every listed change of
    /// the rows it concerns.
    pub fn take_back_signed_draft(&mut self, signed: &SignedDraft) -> Result<()> {
        let other = match &signed.signing {
            Signing::Becomes { replaces, .. } => replaces.as_ref(),
            Signing::Keeps(_) | Signing::Cancelled => None,
        };
        let transaction = self.connection.transaction().context(SAVE)?;
        for id in [Some(&signed.draft), other].into_iter().flatten() {
            transaction
                .execute("DELETE FROM entry_change WHERE condition = ?1", [id])
                .context(SAVE)?;
        }
        transaction
            .execute("DELETE FROM signed_draft WHERE draft = ?1", [&signed.draft])
            .context(SAVE)?;
        transaction.commit().context(SAVE)
    }

    /// Forgets a signed draft that is no longer in the workbook. What is
    /// still to change belongs to its new number.
    pub fn finish_signed_draft(&mut self, signed: &SignedDraft) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        if let Signing::Keeps(number) | Signing::Becomes { number, .. } = &signed.signing {
            transaction
                .execute(
                    "UPDATE OR REPLACE entry_change SET condition = ?2 WHERE condition = ?1",
                    [&signed.draft, number],
                )
                .context(SAVE)?;
        }
        transaction
            .execute("DELETE FROM signed_draft WHERE draft = ?1", [&signed.draft])
            .context(SAVE)?;
        transaction.commit().context(SAVE)
    }

    /// Adds a new condition and returns its position.
    pub fn add_entry(&mut self, origin: &str, draft: &EntryDraft) -> Result<i64> {
        let transaction = self.connection.transaction().context(SAVE)?;
        transaction
            .execute("INSERT INTO entry (origin) VALUES (?1)", [origin])
            .context(SAVE)?;
        let id = transaction.last_insert_rowid();
        for (field, value) in draft.iter() {
            transaction
                .execute(
                    "INSERT INTO entry_field VALUES (?1, ?2, ?3)",
                    params![id, field.code(), value],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)?;
        Ok(id)
    }

    /// Changes fields of a condition, `None` empties one. It has to be
    /// confirmed and written again.
    pub fn save_entry_fields(
        &mut self,
        id: i64,
        fields: &[(EntryField, Option<&str>)],
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for (field, value) in fields {
            match value {
                Some(value) => transaction.execute(
                    "INSERT OR REPLACE INTO entry_field VALUES (?1, ?2, ?3)",
                    params![id, field.code(), value],
                ),
                None => transaction.execute(
                    "DELETE FROM entry_field WHERE entry = ?1 AND field = ?2",
                    params![id, field.code()],
                ),
            }
            .context(SAVE)?;
        }
        transaction
            .execute(
                "UPDATE entry SET confirmed = 0, file = NULL, day = NULL WHERE id = ?1",
                [id],
            )
            .context(SAVE)?;
        transaction.commit().context(SAVE)
    }

    /// Remembers that the user checked a condition.
    pub fn confirm_entry(&self, id: i64) -> Result<()> {
        self.connection
            .execute("UPDATE entry SET confirmed = 1 WHERE id = ?1", [id])
            .context(SAVE)?;
        Ok(())
    }

    /// Remembers the file that conditions were written to on a day.
    pub fn entries_written(&mut self, ids: &[i64], file: &str, day: u32) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for id in ids {
            transaction
                .execute(
                    "UPDATE entry SET file = ?2, day = ?3 WHERE id = ?1",
                    params![id, file, day],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Takes a condition off the list. Once it was written, its number stays
    /// given out, because it can be in the workbook.
    pub fn remove_entry(&mut self, id: i64) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        let number: Option<String> = transaction
            .query_row(
                "SELECT value FROM entry_field JOIN entry ON entry.id = entry
                 WHERE entry = ?1 AND field = ?2 AND file IS NOT NULL",
                params![id, EntryField::Number.code()],
                |row| row.get(0),
            )
            .optional()
            .context(SAVE)?;
        if let Some(number) = number {
            transaction
                .execute("INSERT OR IGNORE INTO given_number VALUES (?1)", [number])
                .context(SAVE)?;
        }
        for delete in [
            "DELETE FROM entry_field WHERE entry = ?1",
            "DELETE FROM entry WHERE id = ?1",
        ] {
            transaction.execute(delete, [id]).context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Remembers cells to change, instead of earlier changes of the same
    /// cells.
    pub fn save_entry_changes(&mut self, changes: &[PlannedChange]) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        insert_changes(&transaction, changes)?;
        transaction.commit().context(SAVE)
    }

    /// Forgets changes, because they are done or no longer wanted.
    pub fn remove_entry_changes(&mut self, changes: &[PlannedChange]) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for change in changes {
            transaction
                .execute(
                    "DELETE FROM entry_change WHERE condition = ?1 AND header = ?2",
                    [&change.id, &change.header],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::*;

    fn draft(number: &str) -> EntryDraft {
        let mut draft = EntryDraft::default();
        draft.set(EntryField::Number, number);
        draft.set(EntryField::Source, "");
        draft
    }

    fn only(store: &Store) -> Result<SavedEntry> {
        let mut entries = store.entries()?.entries;
        entries.pop().context("no entry")
    }

    #[test]
    fn test_entries_are_kept_until_removed() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert_eq!(store.entries()?, SavedEntries::default());
        let id = store.add_entry("acme|bonus", &draft("W-1"))?;
        let expected = SavedEntry {
            id,
            origin: "acme|bonus".to_owned(),
            draft: draft("W-1"),
            confirmed: false,
            written: None,
        };
        assert_eq!(only(&store)?, expected);
        store.confirm_entry(id)?;
        assert!(only(&store)?.confirmed);
        store.entries_written(&[id], "a.xlsx", 20_000)?;
        assert_eq!(only(&store)?.written, Some(("a.xlsx".to_owned(), 20_000)));
        let fields = [
            (EntryField::Number, Some("W-2")),
            (EntryField::Source, None),
        ];
        store.save_entry_fields(id, &fields)?;
        let changed = only(&store)?;
        assert!(!changed.confirmed && changed.written.is_none());
        assert_eq!(changed.draft.get(EntryField::Number), Some("W-2"));
        assert_eq!(changed.draft.get(EntryField::Source), None);
        store.remove_entry(id)?;
        assert_eq!(store.entries()?, SavedEntries::default(), "never written");
        Ok(())
    }

    #[test]
    fn test_numbers_stay_given_out_once_written() -> Result<()> {
        let mut store = Store::in_memory()?;
        let id = store.add_entry("", &draft("W-1"))?;
        store.entries_written(&[id], "a.xlsx", 20_000)?;
        store.remove_entry(id)?;
        let saved = store.entries()?;
        assert_eq!(saved.entries, []);
        assert_eq!(saved.given, BTreeSet::from(["W-1".to_owned()]));
        Ok(())
    }

    #[test]
    fn test_signed_drafts_are_kept_with_their_changes() -> Result<()> {
        let mut store = Store::in_memory()?;
        let change = |id: &str, header: &str| PlannedChange {
            id: id.to_owned(),
            header: header.to_owned(),
            new: EntryCell::Empty,
        };
        let signed = |draft: &str, signing| SignedDraft {
            draft: draft.to_owned(),
            signing,
        };
        let kept = signed("T-1", Signing::Keeps("W-1".to_owned()));
        let new = Signing::Becomes {
            number: "W-9".to_owned(),
            replaces: Some("W-2".to_owned()),
        };
        let new = signed("T-2", new);
        let other = change("W-3", "a");
        store.save_entry_changes(std::slice::from_ref(&other))?;
        store.save_signed_draft(&kept, &[change("T-1", "a")])?;
        store.save_signed_draft(&new, &[change("T-2", "a"), change("W-2", "a")])?;
        assert_eq!(store.entries()?.signed, [kept.clone(), new.clone()]);
        assert_eq!(store.entries()?.changes.len(), 4);
        store.take_back_signed_draft(&kept)?;
        assert_eq!(store.entries()?.signed, std::slice::from_ref(&new));
        assert_eq!(store.entries()?.changes.len(), 3, "without that of T-1");
        store.finish_signed_draft(&new)?;
        let saved = store.entries()?;
        assert_eq!(saved.signed, []);
        assert_eq!(
            saved.changes,
            [other, change("W-9", "a"), change("W-2", "a")]
        );
        store.save_signed_draft(&new, &[change("T-2", "a"), change("W-2", "a")])?;
        store.take_back_signed_draft(&new)?;
        let cancelled = signed("T-3", Signing::Cancelled);
        store.save_signed_draft(&cancelled, &[])?;
        assert_eq!(store.entries()?.signed, std::slice::from_ref(&cancelled));
        store.finish_signed_draft(&cancelled)?;
        assert_eq!(store.entries()?.signed, []);
        let ids: Vec<String> = store
            .entries()?
            .changes
            .into_iter()
            .map(|own| own.id)
            .collect();
        assert_eq!(ids, ["W-3", "W-9"]);
        Ok(())
    }

    #[test]
    fn test_changes_replace_those_of_the_same_cell() -> Result<()> {
        let mut store = Store::in_memory()?;
        let change = |header: &str, new: EntryCell| PlannedChange {
            id: "W-1".to_owned(),
            header: header.to_owned(),
            new,
        };
        let changes = [
            change("a", EntryCell::Empty),
            change("b", EntryCell::Text("7".to_owned())),
            change("c", EntryCell::Day(20_000)),
            change("d", EntryCell::Number(Decimal::ONE)),
            change("e", EntryCell::Share(Decimal::new(412, 4))),
        ];
        store.save_entry_changes(&changes)?;
        assert_eq!(store.entries()?.changes, changes);
        let other = change("a", EntryCell::Number(Decimal::new(35, 3)));
        store.save_entry_changes(std::slice::from_ref(&other))?;
        store.remove_entry_changes(&changes[1..])?;
        assert_eq!(store.entries()?.changes, [other]);
        Ok(())
    }
}
