//! The tickets that new conditions come from.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use rusqlite::{Transaction, params};
use soda_core::{
    ExportedTicket, NoEntry, TakenOver, TicketCheck, TicketNotes, TicketYear, ticket_number,
};

use crate::Store;

const READ: &str = "cannot read the tickets";
const SAVE: &str = "cannot remember the ticket";

/// The settings of the tickets.
const LAST: &str = "ticket-last";
const CHECKERS: [&str; 2] = ["ticket-checker-1", "ticket-checker-2"];
const EXPORT: &str = "ticket-export";
const EXPORT_DAY: &str = "ticket-export-day";

/// Everything that is known about tickets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedTickets {
    /// The tickets that are tracked.
    pub tickets: BTreeMap<String, TicketNotes>,
    /// All tickets of the last export.
    pub export: BTreeMap<String, ExportedTicket>,
    /// The last export's file and the day it was read, counted from
    /// 1970-01-01.
    pub export_file: Option<(String, u32)>,
    /// The highest ticket number that was taken over; `None` before that.
    pub last: Option<u32>,
    /// Who checks.
    pub checkers: [String; 2],
    /// The names of the purchasers by their codes.
    pub purchasers: BTreeMap<String, String>,
}

fn insert(transaction: &Transaction<'_>, key: &str, notes: &TicketNotes) -> Result<()> {
    transaction
        .execute(
            "INSERT OR REPLACE INTO ticket
             (key, relevant, cancelled, entered, comment, response, responded, no_entry)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                key,
                notes.relevant,
                notes.cancelled,
                notes.entered,
                notes.comment,
                notes.response,
                notes.responded,
                notes.no_entry.map(NoEntry::code)
            ],
        )
        .context(SAVE)?;
    transaction
        .execute("DELETE FROM ticket_check WHERE ticket = ?1", [key])
        .context(SAVE)?;
    for (place, check) in (1..).zip(&notes.checks) {
        if let Some(check) = check {
            transaction
                .execute(
                    "INSERT INTO ticket_check VALUES (?1, ?2, ?3, ?4)",
                    params![key, place, check.day, check.finding],
                )
                .context(SAVE)?;
        }
    }
    transaction
        .execute("DELETE FROM ticket_year WHERE ticket = ?1", [key])
        .context(SAVE)?;
    for (year, own) in &notes.years {
        transaction
            .execute(
                "INSERT INTO ticket_year VALUES (?1, ?2, ?3, ?4, ?5)",
                params![key, year, own.had_rows, own.entered, own.is_needed],
            )
            .context(SAVE)?;
    }
    Ok(())
}

/// Tracks the tickets of the export that came after those taken over.
fn add_new(transaction: &Transaction<'_>, last: Option<u32>) -> Result<()> {
    let Some(last) = last else {
        return Ok(());
    };
    let keys: Vec<String> = transaction
        .prepare("SELECT key FROM ticket_export")
        .context(READ)?
        .query_map([], |row| row.get(0))
        .context(READ)?
        .collect::<Result<_, _>>()
        .context(READ)?;
    let is_new = |key: &&String| ticket_number(key).is_some_and(|number| number > last);
    for key in keys.iter().filter(is_new) {
        transaction
            .execute("INSERT OR IGNORE INTO ticket (key) VALUES (?1)", [key])
            .context(SAVE)?;
    }
    Ok(())
}

fn set(transaction: &Transaction<'_>, name: &str, value: &str) -> Result<()> {
    transaction
        .execute(
            "INSERT OR REPLACE INTO setting VALUES (?1, ?2)",
            [name, value],
        )
        .context(SAVE)?;
    Ok(())
}

impl Store {
    /// Everything that is known about tickets.
    pub fn tickets(&self) -> Result<SavedTickets> {
        let mut saved = SavedTickets {
            tickets: self.ticket_notes()?,
            export: self.exported_tickets()?,
            last: self.ticket_last()?,
            ..SavedTickets::default()
        };
        for (name, setting) in saved.checkers.iter_mut().zip(CHECKERS) {
            *name = self.setting(setting)?.unwrap_or_default();
        }
        let day = self.setting(EXPORT_DAY)?;
        let day = day.and_then(|day| day.parse().ok());
        saved.export_file = self.setting(EXPORT)?.zip(day);
        saved.purchasers = self
            .connection
            .prepare("SELECT code, name FROM purchaser")
            .context(READ)?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .context(READ)?
            .collect::<Result<_, _>>()
            .context(READ)?;
        Ok(saved)
    }

    fn ticket_last(&self) -> Result<Option<u32>> {
        let last = self.setting(LAST)?;
        last.map(|last| last.parse().context(READ)).transpose()
    }

    fn ticket_notes(&self) -> Result<BTreeMap<String, TicketNotes>> {
        let mut tickets: BTreeMap<String, TicketNotes> = self
            .connection
            .prepare(
                "SELECT key, relevant, cancelled, entered, comment, response, responded, no_entry
                 FROM ticket",
            )
            .context(READ)?
            .query_map([], |row| {
                let no_entry: Option<String> = row.get(7)?;
                let notes = TicketNotes {
                    // The table only takes known reasons.
                    no_entry: no_entry.as_deref().and_then(NoEntry::from_code),
                    relevant: row.get(1)?,
                    cancelled: row.get(2)?,
                    entered: row.get(3)?,
                    comment: row.get(4)?,
                    response: row.get(5)?,
                    responded: row.get(6)?,
                    years: BTreeMap::new(),
                    checks: [None, None],
                };
                Ok((row.get(0)?, notes))
            })
            .context(READ)?
            .collect::<Result<_, _>>()
            .context(READ)?;
        let mut statement = self
            .connection
            .prepare("SELECT ticket, place, day, finding FROM ticket_check")
            .context(READ)?;
        let mut rows = statement.query([]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let (key, place): (String, u32) = (row.get(0)?, row.get(1)?);
            let check = TicketCheck {
                day: row.get(2)?,
                finding: row.get(3)?,
            };
            let notes = tickets.get_mut(&key);
            let slot = notes.and_then(|notes| match place {
                1 => notes.checks.first_mut(),
                _ => notes.checks.last_mut(),
            });
            if let Some(slot) = slot {
                *slot = Some(check);
            }
        }
        let mut statement = self
            .connection
            .prepare("SELECT ticket, year, had_rows, entered, needed FROM ticket_year")
            .context(READ)?;
        let mut rows = statement.query([]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let (key, year): (String, u16) = (row.get(0)?, row.get(1)?);
            let own = TicketYear {
                had_rows: row.get(2)?,
                entered: row.get(3)?,
                is_needed: row.get(4)?,
            };
            if let Some(notes) = tickets.get_mut(&key) {
                notes.years.insert(year, own);
            }
        }
        Ok(tickets)
    }

    fn exported_tickets(&self) -> Result<BTreeMap<String, ExportedTicket>> {
        self.connection
            .prepare(
                "SELECT key, summary, kind, status, supplier, post_process, step
                 FROM ticket_export",
            )
            .context(READ)?
            .query_map([], |row| {
                let ticket = ExportedTicket {
                    key: row.get(0)?,
                    summary: row.get(1)?,
                    kind: row.get(2)?,
                    status: row.get(3)?,
                    supplier: row.get(4)?,
                    post_process: row.get(5)?,
                    step: row.get(6)?,
                };
                Ok((ticket.key.clone(), ticket))
            })
            .context(READ)?
            .collect::<Result<_, _>>()
            .context(READ)
    }

    /// Keeps an export in place of the one before and tracks its new tickets.
    pub fn save_ticket_export(
        &mut self,
        file: &str,
        day: u32,
        tickets: &[ExportedTicket],
    ) -> Result<()> {
        let last = self.ticket_last()?;
        let transaction = self.connection.transaction().context(SAVE)?;
        transaction
            .execute("DELETE FROM ticket_export", [])
            .context(SAVE)?;
        {
            let mut statement = transaction
                .prepare("INSERT OR REPLACE INTO ticket_export VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")
                .context(SAVE)?;
            for one in tickets {
                statement
                    .execute([
                        &one.key,
                        &one.summary,
                        &one.kind,
                        &one.status,
                        &one.supplier,
                        &one.post_process,
                        &one.step,
                    ])
                    .context(SAVE)?;
            }
        }
        set(&transaction, EXPORT, file)?;
        set(&transaction, EXPORT_DAY, &day.to_string())?;
        add_new(&transaction, last)?;
        transaction.commit().context(SAVE)
    }

    /// Tracks the tickets of the tracking file. Those that are tracked
    /// already keep what is known about them.
    pub fn take_over_tickets(
        &mut self,
        taken: &TakenOver,
        checkers: &[String; 2],
        purchasers: &BTreeMap<String, String>,
    ) -> Result<()> {
        let known = self.ticket_notes()?;
        let last = taken.last.max(self.ticket_last()?);
        let transaction = self.connection.transaction().context(SAVE)?;
        for (key, notes) in &taken.tickets {
            if !known.contains_key(key) {
                insert(&transaction, key, notes)?;
            }
        }
        for (setting, name) in CHECKERS.into_iter().zip(checkers) {
            set(&transaction, setting, name)?;
        }
        for (code, name) in purchasers {
            transaction
                .execute(
                    "INSERT OR REPLACE INTO purchaser VALUES (?1, ?2)",
                    [code, name],
                )
                .context(SAVE)?;
        }
        if let Some(last) = last {
            set(&transaction, LAST, &last.to_string())?;
        }
        add_new(&transaction, last)?;
        transaction.commit().context(SAVE)
    }

    /// Remembers what was entered about tickets; new ones are tracked from
    /// now on.
    pub fn save_tickets<'a>(
        &mut self,
        tickets: impl IntoIterator<Item = (&'a str, &'a TicketNotes)>,
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for (key, notes) in tickets {
            insert(&transaction, key, notes)?;
        }
        transaction.commit().context(SAVE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exported(key: &str, status: &str) -> ExportedTicket {
        ExportedTicket {
            key: key.to_owned(),
            status: status.to_owned(),
            supplier: "Acme".to_owned(),
            ..ExportedTicket::default()
        }
    }

    fn notes() -> TicketNotes {
        TicketNotes {
            relevant: Some(true),
            no_entry: None,
            cancelled: Some(false),
            entered: Some(5),
            comment: "mine".to_owned(),
            checks: [
                None,
                Some(TicketCheck {
                    day: None,
                    finding: "wrong".to_owned(),
                }),
            ],
            response: "fixed".to_owned(),
            responded: Some(6),
            years: BTreeMap::from([
                (
                    2025,
                    TicketYear {
                        had_rows: Some(true),
                        entered: Some(5),
                        is_needed: false,
                    },
                ),
                (
                    2026,
                    TicketYear {
                        had_rows: None,
                        entered: None,
                        is_needed: true,
                    },
                ),
            ]),
        }
    }

    #[test]
    fn test_reasons_for_no_entry_are_kept() -> Result<()> {
        let mut store = Store::in_memory()?;
        for reason in [None, Some(NoEntry::OtherContract), Some(NoEntry::Nothing)] {
            let mut notes = TicketNotes::default();
            notes.set_no_entry(reason, 7);
            store.save_tickets([("ABC-1", &notes)])?;
            assert_eq!(store.tickets()?.tickets.get("ABC-1"), Some(&notes));
        }
        Ok(())
    }

    #[test]
    fn test_only_tickets_after_the_last_one_are_new() -> Result<()> {
        let mut store = Store::in_memory()?;
        let export = [exported("ABC-7", "Open"), exported("ABC-9", "Open")];
        store.save_ticket_export("export.xlsx", 3, &export)?;
        assert!(store.tickets()?.tickets.is_empty(), "nothing is taken over");
        let taken = TakenOver {
            tickets: BTreeMap::from([("ABC-5".to_owned(), notes())]),
            last: Some(8),
        };
        let names = ["Ann".to_owned(), "Bob".to_owned()];
        let purchasers = BTreeMap::from([("EM".to_owned(), "Eve".to_owned())]);
        store.take_over_tickets(&taken, &names, &purchasers)?;
        let saved = store.tickets()?;
        let keys = |saved: &SavedTickets| saved.tickets.keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(&saved), ["ABC-5", "ABC-9"]);
        assert_eq!(saved.tickets.get("ABC-5"), Some(&notes()));
        assert_eq!((saved.last, saved.checkers), (Some(8), names.clone()));
        assert_eq!(saved.purchasers, purchasers);
        assert_eq!(saved.export_file, Some(("export.xlsx".to_owned(), 3)));

        let mut changed = notes();
        changed.checks = [None, None];
        store.save_tickets([("ABC-5", &changed), ("ABC-7", &TicketNotes::default())])?;
        let export = [exported("ABC-9", "Closed"), exported("ABC-10", "Open")];
        store.save_ticket_export("newer.xlsx", 4, &export)?;
        // Taking over once more changes nothing that is known.
        store.take_over_tickets(&taken, &names, &purchasers)?;
        let saved = store.tickets()?;
        assert_eq!(keys(&saved), ["ABC-10", "ABC-5", "ABC-7", "ABC-9"]);
        assert_eq!(saved.tickets.get("ABC-5"), Some(&changed));
        let status = saved.export.get("ABC-9").map(|own| own.status.as_str());
        assert_eq!((status, saved.export.len()), (Some("Closed"), 2));
        Ok(())
    }
}
