//! Rows that a new contract replaces or does not have.

use std::collections::BTreeSet;

use anyhow::Result;
use soda_core::{CellChange, EntryField, EntryRow, PlannedChange, SignedDraft, Signing};
use soda_store::Store;

use super::EntryList;

/// What becomes of a row that a new contract does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowEnd {
    /// Nothing changes.
    Stays,
    /// It was invoiced, so it is only cancelled.
    Cancelled,
    /// It is deleted.
    Deleted,
}

fn planned(changes: &[CellChange]) -> Vec<PlannedChange> {
    changes.iter().map(PlannedChange::from).collect()
}

impl EntryList {
    /// True if a row is about to get a status.
    fn gets_status(&self, id: &str, status: &str) -> bool {
        let mut changes = self.saved.changes.iter();
        changes.any(|change| change.id == id && change.new.to_string() == status)
    }

    /// True if a supplier has a draft for every year, in the workbook or on
    /// the list. Only such a contract replaces others.
    fn has_permanent_draft(&self, supplier: &str) -> bool {
        let entries = self.saved.entries.iter();
        let mut entries = entries.map(|entry| &entry.draft).filter(|draft| {
            draft.get(EntryField::Supplier) == Some(supplier)
                && draft.get(EntryField::Signed) == Some("no")
        });
        let is_open = |row: &&EntryRow| {
            row.get(EntryField::Supplier) == supplier
                && row.get(EntryField::Signed) == "no"
                && self.signed_as(row.id()).is_none()
        };
        entries.any(|draft| draft.get(EntryField::Validity) == Some("permanent"))
            || self
                .drafts()
                .into_iter()
                .filter(is_open)
                .any(EntryRow::is_permanent)
    }

    /// The signed rows that still count next to a supplier's drafts, and
    /// whether they are likely to be replaced.
    pub(crate) fn replaceable(&self, supplier: &str) -> Vec<(&EntryRow, bool)> {
        let Ok(book) = &self.book else {
            return Vec::new();
        };
        let is_replacing = self.has_permanent_draft(supplier);
        let rows = book.counting(supplier).into_iter();
        rows.filter(|row| !self.is_taken(row.id()) && !self.gets_status(row.id(), "improbable"))
            .map(|row| (row, is_replacing && row.is_permanent()))
            .collect()
    }

    /// True if a supplier's permanent rows come from one ticket at most.
    fn has_one_ticket(&self, supplier: &str) -> bool {
        let books = self.book.iter();
        let rows = books.flat_map(|book| book.signed_rows(supplier));
        let rows = rows.filter(|row| row.is_permanent());
        let tickets: BTreeSet<&str> = rows.map(|row| row.get(EntryField::Ticket)).collect();
        tickets.len() <= 1
    }

    /// The signed rows that a supplier's new contract does not have, and what
    /// should become of them. With the contract at hand those that it mentions
    /// are left out too.
    ///
    /// Rows of the supplier's other contracts must not be lost, so something is
    /// only suggested for rows that a draft replaced, or if the contract is
    /// known and the supplier has no other one.
    pub(crate) fn dropped(
        &self,
        supplier: &str,
        mentioned: Option<&BTreeSet<String>>,
    ) -> Vec<(&EntryRow, RowEnd)> {
        let Ok(book) = &self.book else {
            return Vec::new();
        };
        let is_meant = |row: &&EntryRow| {
            mentioned.is_none_or(|ids| !ids.contains(row.id())) && !self.is_taken(row.id())
        };
        let is_only_contract = mentioned.is_some() && self.has_one_ticket(supplier);
        let rows = book.dropped(supplier).into_iter().filter(is_meant);
        rows.map(|row| {
            let is_likely = is_only_contract || book.is_improbable(row.id());
            let end = match self.was_invoiced(row.id()) {
                Some(true) if is_likely && row.is_permanent() => RowEnd::Cancelled,
                Some(false) if is_likely && row.is_permanent() => RowEnd::Deleted,
                _ => RowEnd::Stays,
            };
            (row, end)
        })
        .collect()
    }

    /// The other drafts of a draft's contract.
    fn siblings(&self, draft: &str) -> Vec<&EntryRow> {
        let drafts = self.drafts();
        let Some(own) = drafts.iter().find(|row| row.id() == draft).copied() else {
            return Vec::new();
        };
        let fields = [EntryField::Supplier, EntryField::Ticket];
        let is_sibling = |row: &&EntryRow| {
            row.id() != draft
                && fields
                    .iter()
                    .all(|field| row.get(*field) == own.get(*field))
        };
        drafts.into_iter().filter(is_sibling).collect()
    }

    /// How many other drafts of a draft's contract nothing is decided about.
    pub(crate) fn open_siblings(&self, draft: &str) -> usize {
        let siblings = self.siblings(draft).into_iter();
        siblings
            .filter(|row| self.signed_as(row.id()).is_none())
            .count()
    }

    /// The remembered rows that a draft's contract replaced, if all its other
    /// drafts were cancelled.
    fn returning(&self, draft: &str) -> Vec<&str> {
        let (Ok(book), drafts) = (&self.book, self.drafts()) else {
            return Vec::new();
        };
        let Some(own) = drafts.iter().find(|row| row.id() == draft) else {
            return Vec::new();
        };
        let is_cancelled = |row: &&EntryRow| {
            let decided = self.signed_as(row.id());
            decided.is_some_and(|one| one.signing == Signing::Cancelled)
        };
        if !self.siblings(draft).iter().all(is_cancelled) {
            return Vec::new();
        }
        let ticket = own.get(EntryField::Ticket);
        let rows = book.signed_rows(own.get(EntryField::Supplier));
        rows.map(EntryRow::id)
            .filter(|id| {
                let remembered = self.saved.replaced.get(*id);
                remembered.is_some_and(|own| own == ticket || own.is_empty())
            })
            .collect()
    }

    /// Remembers that a draft was cancelled. The rows it replaced count again
    /// if it was the last one of its contract.
    pub(crate) fn cancel_draft(&mut self, draft: &str, store: &mut Store) -> Result<()> {
        let mut changes = Vec::new();
        let mut undone = Vec::new();
        if let Ok(book) = &self.book {
            for id in self.returning(draft) {
                changes.append(&mut planned(&book.count_again(id)));
                // Those that never got into the workbook.
                undone.append(&mut planned(&book.make_improbable(id)));
            }
        }
        let cancelled = SignedDraft {
            draft: draft.to_owned(),
            signing: Signing::Cancelled,
        };
        store.remove_entry_changes(self.year(), &undone)?;
        store.save_signed_draft(self.year(), &cancelled, &changes)?;
        self.saved = store.entries(self.year())?;
        Ok(())
    }

    /// Takes back what was decided about a draft.
    pub(crate) fn take_back(&self, signed: &SignedDraft, store: &mut Store) -> Result<()> {
        if let (Ok(book), Signing::Cancelled) = (&self.book, &signed.signing) {
            let rows = self.returning(&signed.draft).into_iter();
            let changes: Vec<_> = rows.flat_map(|id| planned(&book.count_again(id))).collect();
            store.remove_entry_changes(self.year(), &changes)?;
        }
        store.take_back_signed_draft(self.year(), signed)
    }

    /// The rows that stay improbable although a draft was cancelled, because
    /// the app did not make them so.
    pub(crate) fn left_improbable(&self, supplier: &str) -> Vec<&EntryRow> {
        let books = self.book.iter();
        let rows = books.flat_map(|book| book.improbable(supplier));
        rows.filter(|row| !self.is_taken(row.id()) && !self.gets_status(row.id(), "certain"))
            .collect()
    }

    /// The rows to delete because a new contract does not have them.
    pub(crate) fn dropped_ids(&self) -> impl Iterator<Item = &str> {
        self.saved.dropped.iter().map(String::as_str)
    }

    /// Makes rows improbable while there are drafts of a ticket.
    pub(crate) fn save_replaced(
        &self,
        ids: &[String],
        ticket: &str,
        store: &mut Store,
    ) -> Result<()> {
        let books = self.book.iter();
        let changes = books.flat_map(|book| ids.iter().flat_map(|id| book.make_improbable(id)));
        let changes: Vec<CellChange> = changes.collect();
        store.save_replaced_rows(self.year(), ids, ticket, &planned(&changes))
    }

    /// Lists what becomes of rows on a day.
    pub(crate) fn save_ends(
        &self,
        ends: &[(String, RowEnd)],
        day: u32,
        store: &mut Store,
    ) -> Result<()> {
        let with = |end: RowEnd| ends.iter().filter(move |(_, own)| *own == end);
        let deleted: Vec<String> = with(RowEnd::Deleted).map(|(id, _)| id.clone()).collect();
        let books = self.book.iter();
        let changes =
            books.flat_map(|book| with(RowEnd::Cancelled).flat_map(|(id, _)| book.cancel(id, day)));
        let changes: Vec<CellChange> = changes.collect();
        store.save_dropped_rows(self.year(), &deleted, &planned(&changes))
    }

    /// Forgets rows that are gone or count again.
    pub(super) fn finish_replaced(&mut self, store: &mut Store) -> Result<()> {
        let Ok(book) = &self.book else {
            return Ok(());
        };
        let gone = self.saved.dropped.iter();
        let gone: Vec<String> = gone.filter(|id| book.rows_with(id) == 0).cloned().collect();
        let replaced = self.saved.replaced.keys();
        let done: Vec<String> = replaced
            .filter(|id| !book.is_improbable(id) && !self.gets_status(id, "improbable"))
            .cloned()
            .collect();
        if !gone.is_empty() || !done.is_empty() {
            store.forget_dropped_rows(self.year(), &gone)?;
            store.forget_replaced_rows(self.year(), &done)?;
            self.saved = store.entries(self.year())?;
        }
        Ok(())
    }
}
