//! The tracked tickets next to the workbook and the new conditions.

pub(crate) mod files;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use soda_core::{
    EntryDraft, EntryField, ExportedTicket, Finished, NoEntry, OverviewTicket, Quarter, Signing,
    Stage, TicketCheck, TicketFacts, TicketLinks, TicketNotes, TicketRow, Todo, overview_rows,
    ticket_number,
};
use soda_store::SavedTickets;

use crate::entries::EntryList;

/// The lists of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TicketTab {
    /// Something has to be entered.
    Enter,
    /// The user has to say what closing meant.
    Closed,
    /// A colleague has to check them.
    Check,
    /// A finding needs an answer.
    Findings,
    /// Something else has to happen first.
    Waiting,
    /// Nothing is left to do.
    Done,
}

impl TicketTab {
    /// All lists from left to right.
    pub(crate) const ALL: [Self; 6] = [
        Self::Enter,
        Self::Closed,
        Self::Check,
        Self::Findings,
        Self::Waiting,
        Self::Done,
    ];

    /// The list for a next step.
    pub(crate) fn of(todo: Todo) -> Self {
        match todo {
            Todo::EnterDraft | Todo::EnterSigned | Todo::NowSigned | Todo::DeleteDrafts => {
                Self::Enter
            }
            Todo::SignedOrCancelled => Self::Closed,
            Todo::Check => Self::Check,
            Todo::Answer | Todo::HasRows => Self::Findings,
            Todo::TooEarly | Todo::AwaitSignature | Todo::Transfer => Self::Waiting,
            Todo::Done(_) => Self::Done,
        }
    }
}

/// The next step in a few words.
pub(crate) fn step_text(todo: Todo) -> &'static str {
    match todo {
        Todo::TooEarly => "Not approved yet",
        Todo::EnterDraft => "Enter as draft",
        Todo::EnterSigned => "Enter as signed",
        Todo::NowSigned => "Draft is now signed",
        Todo::SignedOrCancelled => "Signed or cancelled?",
        Todo::DeleteDrafts => "Delete the draft",
        Todo::Transfer => "Bring into the workbook",
        Todo::AwaitSignature => "Waits for signature",
        Todo::Check => "To be checked",
        Todo::Answer => "Answer the finding",
        Todo::HasRows => "Has rows after all",
        Todo::Done(Finished::NoEntry(reason)) => reason.map_or("Not relevant", NoEntry::text),
        Todo::Done(Finished::Cancelled) => "Cancelled",
        Todo::Done(Finished::Checked) => "Checked",
    }
}

/// A check in a file that differs from the one known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Conflict {
    /// The ticket.
    pub(crate) key: String,
    /// 0 for the first colleague, 1 for the second.
    pub(crate) place: usize,
    /// What the file says.
    pub(crate) read: TicketCheck,
}

/// Everything about one ticket.
#[derive(Debug, Clone)]
pub(crate) struct Ticket<'a> {
    pub(crate) key: &'a str,
    /// What the ticket system says; `None` if the export does not have it.
    pub(crate) exported: Option<&'a ExportedTicket>,
    pub(crate) notes: &'a TicketNotes,
    pub(crate) rows: &'a [TicketRow],
    pub(crate) todo: Todo,
}

/// The tracked tickets.
#[derive(Debug, Clone)]
pub(crate) struct TicketList {
    saved: SavedTickets,
    rows: BTreeMap<String, Vec<TicketRow>>,
    conflicts: Vec<Conflict>,
    links: TicketLinks,
}

impl TicketList {
    /// The saved tickets with the workbook's rows.
    pub(crate) fn new(saved: SavedTickets, rows: Vec<TicketRow>, links: TicketLinks) -> Self {
        let mut own: BTreeMap<String, Vec<TicketRow>> = BTreeMap::new();
        for row in rows {
            own.entry(row.ticket.clone()).or_default().push(row);
        }
        Self {
            saved,
            rows: own,
            conflicts: Vec::new(),
            links,
        }
    }

    /// Where the tickets are.
    pub(crate) fn links(&self) -> &TicketLinks {
        &self.links
    }

    pub(crate) fn saved(&self) -> &SavedTickets {
        &self.saved
    }

    /// Takes over what the database has after a change.
    pub(crate) fn set_saved(&mut self, saved: SavedTickets) {
        self.saved = saved;
    }

    /// The tickets whose rows came or went since the last workbook. A day is
    /// noted once rows came, but not for those that were there at the start.
    pub(crate) fn seen(&self, day: u32) -> Vec<(String, TicketNotes)> {
        let tickets = self.saved.tickets.iter();
        let seen = tickets.filter_map(|(key, notes)| {
            let has_rows = self.rows.contains_key(key);
            if notes.had_rows == Some(has_rows) {
                return None;
            }
            let mut own = notes.clone();
            own.had_rows = Some(has_rows);
            if has_rows && notes.had_rows == Some(false) {
                own.entered = own.entered.or(Some(day));
            }
            Some((key.clone(), own))
        });
        seen.collect()
    }

    /// A tracked ticket.
    pub(crate) fn ticket<'a>(&'a self, key: &str, entries: &EntryList) -> Option<Ticket<'a>> {
        let (key, notes) = self.saved.tickets.get_key_value(key)?;
        Some(self.of(key, notes, entries))
    }

    fn of<'a>(&'a self, key: &'a str, notes: &'a TicketNotes, entries: &EntryList) -> Ticket<'a> {
        let exported = self.saved.export.get(key);
        let rows = self
            .rows
            .get(key)
            .map_or_else(Default::default, Vec::as_slice);
        let drafts = rows.iter().filter(|row| !row.is_signed);
        let decided = drafts
            .clone()
            .filter(|row| entries.signed_as(&row.id).is_some());
        let facts = TicketFacts {
            stage: exported.map(ExportedTicket::stage),
            notes,
            signed: rows.iter().filter(|row| row.is_signed).count(),
            drafts: drafts.count(),
            decided: decided.count(),
            planned: entries.planned(key),
        };
        Ticket {
            key,
            exported,
            notes,
            rows,
            todo: facts.todo(),
        }
    }

    /// Every tracked ticket, oldest first.
    pub(crate) fn tickets<'a>(&'a self, entries: &EntryList) -> Vec<Ticket<'a>> {
        let tickets = self.saved.tickets.iter();
        let mut tickets: Vec<_> = tickets
            .map(|(key, notes)| self.of(key, notes, entries))
            .collect();
        tickets.sort_by_key(|ticket| ticket_number(ticket.key));
        tickets
    }

    /// The ticket of the export with a number or key.
    pub(crate) fn exported(&self, text: &str) -> Option<&str> {
        let number = text.trim().parse().ok().or_else(|| ticket_number(text))?;
        let mut keys = self.saved.export.keys();
        keys.find(|key| ticket_number(key) == Some(number))
            .map(String::as_str)
    }

    /// The name of a ticket's leading purchaser, or the code.
    pub(crate) fn purchaser(&self, rows: &[TicketRow]) -> String {
        let code = rows.iter().map(|row| row.purchaser.as_str());
        let code = code.into_iter().find(|code| !code.is_empty());
        let code = code.unwrap_or_default();
        let name = self.saved.purchasers.get(code);
        name.map_or(code, String::as_str).to_owned()
    }

    /// Who checks in a place.
    pub(crate) fn checker(&self, place: usize) -> String {
        let name = self
            .saved
            .checkers
            .get(place)
            .filter(|name| !name.is_empty());
        name.cloned()
            .unwrap_or_else(|| format!("Colleague {}", place + 1))
    }

    /// The checks of a file that differ.
    pub(crate) fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }

    pub(crate) fn set_conflicts(&mut self, conflicts: Vec<Conflict>) {
        self.conflicts = conflicts;
    }

    /// The difference was decided.
    pub(crate) fn settle(&mut self, conflict: &Conflict) {
        self.conflicts.retain(|own| own != conflict);
    }

    /// The tickets with checks that a file adds, how many there are, and those
    /// that differ. Checks of tickets that are not tracked stay out.
    pub(crate) fn read_checks(
        &self,
        read: &BTreeMap<String, (TicketNotes, bool)>,
    ) -> (Vec<(String, TicketNotes)>, Vec<Conflict>) {
        let (mut changed, mut conflicts) = (Vec::new(), Vec::new());
        for (key, (read, _)) in read {
            let Some(notes) = self.saved.tickets.get(key) else {
                continue;
            };
            let mut own = notes.clone();
            let different = own.merge_checks(&read.checks).into_iter();
            conflicts.extend(different.filter_map(|place| {
                Some(Conflict {
                    key: key.clone(),
                    place,
                    read: read.checks.get(place)?.clone()?,
                })
            }));
            if own != *notes {
                changed.push((key.clone(), own));
            }
        }
        (changed, conflicts)
    }

    /// A new condition for a ticket, as far as the ticket says something.
    pub(crate) fn draft(&self, key: &str, entries: &EntryList) -> Option<EntryDraft> {
        let ticket = self.ticket(key, entries)?;
        let book = entries.book().ok()?;
        let own = ticket.rows.first().map(|row| row.supplier.as_str());
        let named = || book.supplier_named(&ticket.exported?.supplier);
        let supplier = own.or_else(named).unwrap_or_default();
        let mut draft = book.empty_draft(supplier);
        draft.set(EntryField::Ticket, key);
        let stage = ticket.exported.map(ExportedTicket::stage);
        if !matches!(stage, Some(Stage::Signed | Stage::Closed)) {
            draft.set(EntryField::Signed, "no");
        }
        Some(draft)
    }

    /// The tickets for the colleagues' sheet: all that are not finished, and
    /// those that were finished in this quarter.
    pub(crate) fn for_overview<'a>(
        &'a self,
        entries: &EntryList,
        quarter: Quarter,
    ) -> Vec<Ticket<'a>> {
        let mut tickets = self.tickets(entries);
        tickets.retain(|ticket| {
            let notes = ticket.notes;
            let checked = notes.checks.iter().flatten().filter_map(|check| check.day);
            let last = checked.chain(notes.entered).chain(notes.responded).max();
            let is_recent = last
                .and_then(Quarter::of_day)
                .is_some_and(|own| own >= quarter);
            !matches!(ticket.todo, Todo::Done(_)) || is_recent
        });
        tickets
    }

    /// The lines of the colleagues' sheet.
    pub(crate) fn overview(
        &self,
        entries: &EntryList,
        quarter: Quarter,
    ) -> Vec<Vec<soda_core::EntryCell>> {
        let tickets = self.for_overview(entries, quarter);
        let known: Vec<_> = tickets
            .iter()
            .map(|ticket| {
                let exported = ticket.exported.cloned();
                let exported = exported.unwrap_or_else(|| ExportedTicket {
                    key: ticket.key.to_owned(),
                    ..ExportedTicket::default()
                });
                (exported, self.purchaser(ticket.rows))
            })
            .collect();
        let lines: Vec<_> = tickets
            .iter()
            .zip(&known)
            .map(|(ticket, (exported, purchaser))| OverviewTicket {
                ticket: exported,
                notes: ticket.notes,
                rows: ticket.rows,
                purchaser,
                step: step_text(ticket.todo),
            })
            .collect();
        overview_rows(&lines, &self.links)
    }
}

/// The drafts of a ticket about which nothing is decided.
pub(crate) fn open_drafts<'a>(
    ticket: &Ticket<'a>,
    entries: &'a EntryList,
) -> impl Iterator<Item = &'a TicketRow> {
    let drafts = ticket.rows.iter().filter(|row| !row.is_signed);
    drafts.filter(|row| entries.signed_as(&row.id).is_none())
}

/// What a draft of a cancelled ticket becomes.
pub(crate) fn cancelled(row: &TicketRow) -> soda_core::SignedDraft {
    soda_core::SignedDraft {
        draft: row.id.clone(),
        signing: Signing::Cancelled,
    }
}

/// Builds files for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use anyhow::Result;
    use rust_xlsxwriter::Workbook as Writer;
    use soda_core::OVERVIEW_HEAD;

    use crate::book::test_support::fill;
    pub(crate) use crate::entries::files::test_support::ticket_workbook as ticket_file;

    /// Rows of tickets: a signed one and two drafts.
    pub(crate) const ROWS: [[&str; 4]; 3] = [
        ["ABC-1", "WKZ-9001", "Marketing", "yes"],
        ["ABC-2", "Temp-0001", "Data", "no"],
        ["ABC-3", "Temp-0003", "Promotion", "no"],
    ];

    /// Tickets 1 to 6; the last one is new.
    pub(crate) fn export_file() -> Result<Vec<u8>> {
        let line = |key, status, supplier| [key, "Renewal", "Kind", status, supplier, "", ""];
        let lines = [
            line("ABC-1", "Post Process", "Acme"),
            line("ABC-2", "Post Process", "Acme"),
            line("ABC-3", "Closed", "Bolt"),
            line("ABC-4", "Approved Contract", "ACME Ltd."),
            line("ABC-5", "Closed", "Acme"),
            line("ABC-6", "Legal Check", "Acme"),
        ];
        let mut rows: Vec<&[&str]> = vec![OVERVIEW_HEAD.get(..7).unwrap_or_default()];
        rows.extend(lines.iter().map(<[&str; 7]>::as_slice));
        let mut writer = Writer::new();
        fill(writer.add_worksheet().set_name("Sheet1")?, 0, &rows)?;
        Ok(writer.save_to_buffer()?)
    }

    /// The third quarter with tickets 1 to 4; the first one was entered.
    /// Ticket 5 was finished in the quarter before.
    pub(crate) fn tracking_file() -> Result<Vec<u8>> {
        let mut first = vec!["ABC-1"];
        first.resize(9, "");
        first.extend(["yes", "yes", "46269", "mine"]);
        let rows: [&[&str]; 5] = [&OVERVIEW_HEAD, &first, &["ABC-2"], &["ABC-3"], &["ABC-4"]];
        let mut writer = Writer::new();
        let sheet = writer.add_worksheet().set_name("Purchaser Match")?;
        fill(sheet, 0, &[&["EM", "Eve"]])?;
        fill(writer.add_worksheet().set_name("OVERVIEW 26-Q3")?, 3, &rows)?;
        let mut last = vec!["ABC-5"];
        last.resize(9, "");
        last.extend(["yes", "yes", "46100", "", "46110", "all good"]);
        let rows: [&[&str]; 2] = [&OVERVIEW_HEAD, &last];
        fill(writer.add_worksheet().set_name("OVERVIEW 26-Q2")?, 3, &rows)?;
        Ok(writer.save_to_buffer()?)
    }
}
