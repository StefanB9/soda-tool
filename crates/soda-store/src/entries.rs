//! New conditions until they are in the workbook.

mod cells;

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, Row, Transaction, params};
use soda_core::{EntryDraft, EntryField, PlannedChange, SignedDraft, Signing, WrittenCell};

use self::cells::{cell_texts, forget_cells, insert_cells, read_cell};
use crate::Store;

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
    /// The cells that were written.
    pub cells: Vec<WrittenCell>,
    /// True once the workbook has them, or the user says that it is right.
    pub done: bool,
}

/// What still has to get into the workbook of a year.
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
    /// The numbers that the lists of other years give out.
    pub elsewhere: Vec<Elsewhere>,
}

/// A number that is used in another year's workbook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Elsewhere {
    /// The number.
    pub number: String,
    /// The condition's supplier; "" if that is not known.
    pub supplier: String,
    /// The condition's name.
    pub name: String,
    /// The number of the draft that gets it, if it was signed.
    pub draft: Option<String>,
}

fn read_change(row: &Row<'_>) -> Result<PlannedChange> {
    let kind: String = row.get(2)?;
    Ok(PlannedChange {
        id: row.get(0)?,
        header: row.get(1)?,
        new: read_cell(&kind, row.get(3)?)?,
    })
}

pub(crate) fn insert_changes(
    transaction: &Transaction<'_>,
    year: u16,
    changes: &[PlannedChange],
) -> Result<()> {
    for change in changes {
        let (kind, value) = cell_texts(&change.new);
        transaction
            .execute(
                "INSERT OR REPLACE INTO entry_change (year, condition, header, kind, value)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![year, change.id, change.header, kind, value],
            )
            .context(SAVE)?;
    }
    Ok(())
}

/// Forgets what was to change in a row.
pub(crate) fn forget_row(transaction: &Transaction<'_>, year: u16, id: &str) -> Result<()> {
    for table in ["entry_change", "dropped_row"] {
        transaction
            .execute(
                &format!("DELETE FROM {table} WHERE year = ?1 AND condition = ?2"),
                params![year, id],
            )
            .context(SAVE)?;
    }
    Ok(())
}

impl Store {
    /// Everything that still has to get into the workbook of a year.
    pub fn entries(&self, year: u16) -> Result<SavedEntries> {
        let mut saved = SavedEntries::default();
        let mut statement = self
            .connection
            .prepare(
                "SELECT id, origin, confirmed, file, day, done FROM entry WHERE year = ?1 ORDER \
                 BY id",
            )
            .context(READ)?;
        let entries = statement.query_and_then([year], |row| {
            let file: Option<String> = row.get(3)?;
            let day: Option<u32> = row.get(4)?;
            anyhow::Ok(SavedEntry {
                id: row.get(0)?,
                origin: row.get(1)?,
                draft: EntryDraft::default(),
                confirmed: row.get(2)?,
                written: file.zip(day),
                cells: Vec::new(),
                done: row.get(5)?,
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
            entry.cells = self.written_cells(entry.id)?;
        }
        let mut statement = self
            .connection
            .prepare(
                "SELECT condition, header, kind, value FROM entry_change
                 WHERE year = ?1 ORDER BY rowid",
            )
            .context(READ)?;
        saved.changes = statement
            .query_and_then([year], read_change)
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
        saved.signed = self.signed_drafts(year)?;
        saved.replaced = self.replaced_rows(year)?;
        saved.dropped = self.dropped_rows(year)?;
        saved.elsewhere = self.elsewhere(year)?;
        Ok(saved)
    }

    /// The numbers that the lists of other years give out. Those of signed
    /// drafts are only known by themselves.
    fn elsewhere(&self, year: u16) -> Result<Vec<Elsewhere>> {
        let field = |field: EntryField| {
            format!(
                "ifnull((SELECT value FROM entry_field
                     WHERE entry = entry.id AND field = '{}'), '')",
                field.code()
            )
        };
        let query = format!(
            "SELECT {}, {}, {}, NULL FROM entry WHERE year <> ?1
             UNION ALL
             SELECT number, '', '', draft FROM signed_draft WHERE year <> ?1 AND number IS NOT NULL",
            field(EntryField::Number),
            field(EntryField::Supplier),
            field(EntryField::Description)
        );
        let rows: Vec<Elsewhere> = self
            .connection
            .prepare(&query)
            .context(READ)?
            .query_map([year], |row| {
                Ok(Elsewhere {
                    number: row.get(0)?,
                    supplier: row.get(1)?,
                    name: row.get(2)?,
                    draft: row.get(3)?,
                })
            })
            .context(READ)?
            .collect::<Result<_, _>>()
            .context(READ)?;
        let rows = rows.into_iter();
        Ok(rows.filter(|own| !own.number.is_empty()).collect())
    }

    fn signed_drafts(&self, year: u16) -> Result<Vec<SignedDraft>> {
        self.connection
            .prepare(
                "SELECT draft, keeps, number, replaces FROM signed_draft
                 WHERE year = ?1 ORDER BY rowid",
            )
            .context(READ)?
            .query_map([year], |row| {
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
        year: u16,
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
                "INSERT OR REPLACE INTO signed_draft VALUES (?1, ?2, ?3, ?4, ?5)",
                params![year, signed.draft, keeps, number, replaces],
            )
            .context(SAVE)?;
        if let Some(id) = keeps {
            // Its row is deleted, and the draft's row gets the number.
            forget_row(&transaction, year, id)?;
        }
        insert_changes(&transaction, year, changes)?;
        transaction.commit().context(SAVE)
    }

    /// Forgets that a draft was signed, together with every listed change of
    /// the rows it concerns.
    pub fn take_back_signed_draft(&mut self, year: u16, signed: &SignedDraft) -> Result<()> {
        let other = match &signed.signing {
            Signing::Becomes { replaces, .. } => replaces.as_ref(),
            Signing::Keeps(_) | Signing::Cancelled => None,
        };
        let transaction = self.connection.transaction().context(SAVE)?;
        for id in [Some(&signed.draft), other].into_iter().flatten() {
            transaction
                .execute(
                    "DELETE FROM entry_change WHERE year = ?1 AND condition = ?2",
                    params![year, id],
                )
                .context(SAVE)?;
        }
        transaction
            .execute(
                "DELETE FROM signed_draft WHERE year = ?1 AND draft = ?2",
                params![year, signed.draft],
            )
            .context(SAVE)?;
        transaction.commit().context(SAVE)
    }

    /// Forgets a signed draft that is no longer in the workbook. What is
    /// still to change belongs to its new number.
    pub fn finish_signed_draft(&mut self, year: u16, signed: &SignedDraft) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        if let Signing::Keeps(number) | Signing::Becomes { number, .. } = &signed.signing {
            transaction
                .execute(
                    "UPDATE OR REPLACE entry_change SET condition = ?3
                     WHERE year = ?1 AND condition = ?2",
                    params![year, signed.draft, number],
                )
                .context(SAVE)?;
        }
        transaction
            .execute(
                "DELETE FROM signed_draft WHERE year = ?1 AND draft = ?2",
                params![year, signed.draft],
            )
            .context(SAVE)?;
        transaction.commit().context(SAVE)
    }

    /// Adds a new condition for a year and returns its position.
    pub fn add_entry(&mut self, year: u16, origin: &str, draft: &EntryDraft) -> Result<i64> {
        let transaction = self.connection.transaction().context(SAVE)?;
        transaction
            .execute(
                "INSERT INTO entry (year, origin) VALUES (?1, ?2)",
                params![year, origin],
            )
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
                "UPDATE entry SET confirmed = 0, file = NULL, day = NULL, done = 0 WHERE id = ?1",
                [id],
            )
            .context(SAVE)?;
        forget_cells(&transaction, id)?;
        transaction.commit().context(SAVE)
    }

    /// Remembers that the user checked a condition.
    pub fn confirm_entry(&self, id: i64) -> Result<()> {
        self.connection
            .execute("UPDATE entry SET confirmed = 1 WHERE id = ?1", [id])
            .context(SAVE)?;
        Ok(())
    }

    /// Remembers the file that conditions were written to on a day, and the
    /// cells of each.
    pub fn entries_written(
        &mut self,
        entries: &[(i64, Vec<WrittenCell>)],
        file: &str,
        day: u32,
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for (id, cells) in entries {
            transaction
                .execute(
                    "UPDATE entry SET file = ?2, day = ?3, done = 0 WHERE id = ?1",
                    params![id, file, day],
                )
                .context(SAVE)?;
            forget_cells(&transaction, *id)?;
            insert_cells(&transaction, *id, cells)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Remembers that the workbook has a condition as it should be.
    pub fn finish_entry(&self, id: i64) -> Result<()> {
        self.connection
            .execute("UPDATE entry SET done = 1 WHERE id = ?1", [id])
            .context(SAVE)?;
        Ok(())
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
            "DELETE FROM entry_cell WHERE entry = ?1",
            "DELETE FROM entry WHERE id = ?1",
        ] {
            transaction.execute(delete, [id]).context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Remembers cells to change, instead of earlier changes of the same
    /// cells.
    pub fn save_entry_changes(&mut self, year: u16, changes: &[PlannedChange]) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        insert_changes(&transaction, year, changes)?;
        transaction.commit().context(SAVE)
    }

    /// Forgets changes, because they are done or no longer wanted.
    pub fn remove_entry_changes(&mut self, year: u16, changes: &[PlannedChange]) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for change in changes {
            transaction
                .execute(
                    "DELETE FROM entry_change WHERE year = ?1 AND condition = ?2 AND header = ?3",
                    params![year, change.id, change.header],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;
    use soda_core::{EntryCell, EntrySheet};

    use super::*;

    fn draft(number: &str) -> EntryDraft {
        let mut draft = EntryDraft::default();
        draft.set(EntryField::Number, number);
        draft.set(EntryField::Source, "");
        draft
    }

    fn cells() -> Vec<WrittenCell> {
        let text = |text: &str| EntryCell::Text(text.to_owned());
        let cell = |sheet, header: &str, new, old| WrittenCell {
            sheet,
            header: header.to_owned(),
            new,
            old,
        };
        let share = EntryCell::Share(Decimal::new(25, 3));
        vec![
            cell(EntrySheet::Conditions, "name", text("Ä"), EntryCell::Empty),
            cell(
                EntrySheet::Conditions,
                "until",
                EntryCell::Empty,
                EntryCell::Day(7),
            ),
            cell(
                EntrySheet::Conditions,
                "share",
                share,
                EntryCell::Number(3.into()),
            ),
            cell(EntrySheet::Figures, "name", text("Dry"), EntryCell::Empty),
        ]
    }

    fn only(store: &Store) -> Result<SavedEntry> {
        let mut entries = store.entries(2026)?.entries;
        entries.pop().context("no entry")
    }

    #[test]
    fn test_entries_are_kept_until_removed() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert_eq!(store.entries(2026)?, SavedEntries::default());
        let id = store.add_entry(2026, "acme|bonus", &draft("W-1"))?;
        let expected = SavedEntry {
            id,
            origin: "acme|bonus".to_owned(),
            draft: draft("W-1"),
            confirmed: false,
            written: None,
            cells: Vec::new(),
            done: false,
        };
        assert_eq!(only(&store)?, expected);
        store.confirm_entry(id)?;
        assert!(only(&store)?.confirmed);
        let cells = cells();
        store.entries_written(&[(id, cells.clone())], "a.xlsx", 20_000)?;
        assert_eq!(only(&store)?.cells, cells);
        store.finish_entry(id)?;
        assert!(only(&store)?.done);
        assert_eq!(only(&store)?.written, Some(("a.xlsx".to_owned(), 20_000)));
        let fields = [
            (EntryField::Number, Some("W-2")),
            (EntryField::Source, None),
        ];
        store.save_entry_fields(id, &fields)?;
        let changed = only(&store)?;
        assert!(!changed.confirmed && changed.written.is_none());
        assert!(
            !changed.done && changed.cells.is_empty(),
            "it is written again"
        );
        assert_eq!(changed.draft.get(EntryField::Number), Some("W-2"));
        assert_eq!(changed.draft.get(EntryField::Source), None);
        store.remove_entry(id)?;
        assert_eq!(
            store.entries(2026)?,
            SavedEntries::default(),
            "never written"
        );
        Ok(())
    }

    #[test]
    fn test_numbers_stay_given_out_once_written() -> Result<()> {
        let mut store = Store::in_memory()?;
        let id = store.add_entry(2026, "", &draft("W-1"))?;
        store.entries_written(&[(id, Vec::new())], "a.xlsx", 20_000)?;
        store.remove_entry(id)?;
        let saved = store.entries(2026)?;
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
        store.save_entry_changes(2026, std::slice::from_ref(&other))?;
        store.save_signed_draft(2026, &kept, &[change("T-1", "a")])?;
        store.save_signed_draft(2026, &new, &[change("T-2", "a"), change("W-2", "a")])?;
        assert_eq!(store.entries(2026)?.signed, [kept.clone(), new.clone()]);
        assert_eq!(store.entries(2026)?.changes.len(), 4);
        store.take_back_signed_draft(2026, &kept)?;
        assert_eq!(store.entries(2026)?.signed, std::slice::from_ref(&new));
        assert_eq!(store.entries(2026)?.changes.len(), 3, "without that of T-1");
        store.finish_signed_draft(2026, &new)?;
        let saved = store.entries(2026)?;
        assert_eq!(saved.signed, []);
        assert_eq!(
            saved.changes,
            [other, change("W-9", "a"), change("W-2", "a")]
        );
        store.save_signed_draft(2026, &new, &[change("T-2", "a"), change("W-2", "a")])?;
        store.take_back_signed_draft(2026, &new)?;
        let cancelled = signed("T-3", Signing::Cancelled);
        store.save_signed_draft(2026, &cancelled, &[])?;
        assert_eq!(
            store.entries(2026)?.signed,
            std::slice::from_ref(&cancelled)
        );
        store.finish_signed_draft(2026, &cancelled)?;
        assert_eq!(store.entries(2026)?.signed, []);
        let ids: Vec<String> = store
            .entries(2026)?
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
        store.save_entry_changes(2026, &changes)?;
        assert_eq!(store.entries(2026)?.changes, changes);
        let other = change("a", EntryCell::Number(Decimal::new(35, 3)));
        store.save_entry_changes(2026, std::slice::from_ref(&other))?;
        store.remove_entry_changes(2026, &changes[1..])?;
        assert_eq!(store.entries(2026)?.changes, [other]);
        Ok(())
    }

    #[test]
    fn test_each_year_has_its_own_list() -> Result<()> {
        let mut store = Store::in_memory()?;
        let mut own = draft("W-1");
        own.set(EntryField::Supplier, "Acme");
        own.set(EntryField::Description, "Bonus");
        store.add_entry(2025, "", &own)?;
        let change = PlannedChange {
            id: "W-2".to_owned(),
            header: "a".to_owned(),
            new: EntryCell::Empty,
        };
        store.save_entry_changes(2025, std::slice::from_ref(&change))?;
        store.save_entry_changes(2026, std::slice::from_ref(&change))?;
        store.save_dropped_rows(2025, &["W-3".to_owned()], &[])?;
        store.save_replaced_rows(2025, &["W-4".to_owned()], "ABC-1", &[])?;
        let signed = SignedDraft {
            draft: "T-1".to_owned(),
            signing: Signing::Becomes {
                number: "W-5".to_owned(),
                replaces: None,
            },
        };
        store.save_signed_draft(2025, &signed, &[])?;
        store.remove_entry_changes(2025, std::slice::from_ref(&change))?;
        let (last, this) = (store.entries(2025)?, store.entries(2026)?);
        assert_eq!((last.entries.len(), last.signed.len()), (1, 1));
        assert_eq!((last.dropped.len(), last.replaced.len()), (1, 1));
        assert_eq!((last.changes, last.elsewhere), (vec![], vec![]));
        let elsewhere = |number: &str, supplier: &str, name: &str| Elsewhere {
            number: number.to_owned(),
            supplier: supplier.to_owned(),
            name: name.to_owned(),
            draft: (number == "W-5").then(|| "T-1".to_owned()),
        };
        let expected = SavedEntries {
            changes: vec![change],
            elsewhere: vec![elsewhere("W-1", "Acme", "Bonus"), elsewhere("W-5", "", "")],
            ..SavedEntries::default()
        };
        assert_eq!(this, expected);
        store.finish_signed_draft(2026, &signed)?;
        assert_eq!(store.entries(2025)?.signed.len(), 1, "of another year");
        Ok(())
    }
}
