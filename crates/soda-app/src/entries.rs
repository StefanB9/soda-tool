//! The new conditions that still have to get into the workbook.

pub(crate) mod files;
mod pasted;
mod replaced;
#[cfg(test)]
pub(crate) mod tests;
mod years;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use anyhow::Result;
use rust_decimal::Decimal;
use soda_core::{
    CellChange, EntryBook, EntryCheck, EntryDraft, EntryField, EntryHint, EntryProblem, EntryRow,
    Numbers, Pasted, PlannedChange, SignedDraft, Signing,
};
use soda_store::{SapFile, SavedEntries, SavedEntry, Store};

pub(crate) use self::replaced::RowEnd;

/// A line of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryItem {
    /// A new condition, by its position in the database.
    Entry(i64),
    /// A cell to change, by its position in the list.
    Change(usize),
    /// A draft that was signed, by its position in the list.
    Signed(usize),
    /// A row to delete, by its position in the list.
    Dropped(usize),
    /// A draft of the workbook, by its position there.
    Draft(usize),
}

/// How far a new condition is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryStatus {
    /// This many things keep it from being confirmed.
    Unfinished(usize),
    /// The user has to confirm it.
    Unconfirmed,
    /// It can be written.
    Ready,
    /// It is in a file.
    Written,
    /// The workbook has it, but not as it was written.
    Differs,
    /// The workbook has it.
    InWorkbook,
}

/// The new conditions and the cells to change in the workbook of a year.
#[derive(Debug, Clone)]
pub(crate) struct EntryList {
    book: Result<Arc<EntryBook>, String>,
    /// The workbook of the other year, if both are open.
    other: Option<Arc<EntryBook>>,
    sap: Option<Arc<SapFile>>,
    /// The conditions with postings of the workbook's year.
    invoiced: Arc<BTreeSet<String>>,
    saved: SavedEntries,
}

/// The year of a workbook; 0 if it cannot be used.
fn year_of(book: &Result<EntryBook, String>) -> u16 {
    book.as_ref().map_or(0, EntryBook::year)
}

impl EntryList {
    /// Reads what is saved for the workbook's year. Changes that the workbook
    /// already has are forgotten.
    pub(crate) fn open(book: Result<EntryBook, String>, store: &mut Store) -> Result<Self> {
        let sap = store.sap()?;
        let mut sums: BTreeMap<&str, Decimal> = BTreeMap::new();
        if let (Ok(book), Some(file)) = (&book, &sap) {
            for one in &file.postings.invoiced {
                if one.quarter.year() == book.year() {
                    *sums.entry(&one.condition).or_default() += one.euros;
                }
            }
        }
        let invoiced = sums.into_iter().filter(|(_, sum)| !sum.is_zero());
        let invoiced = invoiced.map(|(id, _)| id.to_owned()).collect();
        let mut list = Self {
            saved: store.entries(year_of(&book))?,
            book: book.map(Arc::new),
            other: None,
            sap: sap.map(Arc::new),
            invoiced: Arc::new(invoiced),
        };
        list.finish_signed(store)?;
        let is_done = |plan: &&PlannedChange| {
            let change = list.resolve(plan);
            change.is_some_and(|change| change.old == change.new)
        };
        let done: Vec<PlannedChange> = list.saved.changes.iter().filter(is_done).cloned().collect();
        if !done.is_empty() {
            store.remove_entry_changes(list.year(), &done)?;
            list.saved = store.entries(list.year())?;
        }
        list.finish_replaced(store)?;
        list.finish_pasted(store)?;
        Ok(list)
    }

    /// Forgets signed drafts that the workbook has.
    fn finish_signed(&mut self, store: &mut Store) -> Result<()> {
        let Ok(book) = &self.book else {
            return Ok(());
        };
        let has = |id: &str| book.numbers().any(|own| own == id);
        let is_done = |one: &&SignedDraft| match &one.signing {
            // Until the old row is deleted its number is there twice.
            Signing::Keeps(id) => !has(&one.draft) && book.rows_with(id) == 1,
            Signing::Becomes { number, .. } if *number == one.draft => {
                has(number) && !book.drafts().any(|row| row.id() == number)
            }
            Signing::Becomes { number, .. } => !has(&one.draft) && has(number),
            Signing::Cancelled => !has(&one.draft),
        };
        let done: Vec<_> = self.saved.signed.iter().filter(is_done).cloned().collect();
        for one in &done {
            store.finish_signed_draft(book.year(), one)?;
        }
        if !done.is_empty() {
            self.saved = store.entries(self.year())?;
        }
        Ok(())
    }

    /// Takes over what the database has after a change.
    pub(crate) fn set_saved(&mut self, saved: SavedEntries) {
        self.saved = saved;
    }

    /// What the workbook knows, or why it cannot be used.
    pub(crate) fn book(&self) -> Result<&EntryBook, &str> {
        self.book.as_deref().map_err(String::as_str)
    }

    /// Why no free number can be suggested.
    pub(crate) fn no_numbers(&self) -> Option<&'static str> {
        match &self.sap {
            None => Some(
                "Load the SAP postings on the first page to get free numbers: some numbers are \
                 only used there. They also say which numbers were invoiced and cannot be used \
                 for another condition.",
            ),
            Some(file) if file.postings.numbers.is_empty() => Some(
                "Load the SAP postings on the first page once more to get free numbers: they were \
                 loaded before the app looked for numbers.",
            ),
            Some(_) => None,
        }
    }

    /// The lines from top to bottom.
    pub(crate) fn items(&self) -> Vec<EntryItem> {
        let entries = self.saved.entries.iter();
        let changes = 0..self.saved.changes.len();
        let signed = 0..self.saved.signed.len();
        entries
            .map(|entry| EntryItem::Entry(entry.id))
            .chain(signed.map(EntryItem::Signed))
            .chain(changes.map(EntryItem::Change))
            .chain((0..self.saved.dropped.len()).map(EntryItem::Dropped))
            .collect()
    }

    /// The drafts of the workbook from top to bottom.
    pub(crate) fn drafts(&self) -> Vec<&EntryRow> {
        self.book.iter().flat_map(|book| book.drafts()).collect()
    }

    /// The position of a draft of the workbook.
    pub(crate) fn draft_with(&self, id: &str) -> Option<usize> {
        self.drafts().iter().position(|row| row.id() == id)
    }

    /// The drafts that were signed.
    pub(crate) fn signed(&self) -> &[SignedDraft] {
        &self.saved.signed
    }

    /// What was decided about a signed draft.
    pub(crate) fn signed_as(&self, draft: &str) -> Option<&SignedDraft> {
        self.saved.signed.iter().find(|one| one.draft == draft)
    }

    /// True if a row is about to be deleted, overwritten or cancelled.
    pub(crate) fn is_taken(&self, id: &str) -> bool {
        let is_own = |one: &SignedDraft| match &one.signing {
            Signing::Keeps(own) => own == id,
            Signing::Becomes { replaces, .. } => replaces.as_deref() == Some(id),
            Signing::Cancelled => one.draft == id,
        };
        let mut entries = self.saved.entries.iter();
        let is_overwritten = entries.any(|entry| entry.draft.get(EntryField::Number) == Some(id));
        let mut cancelled = self
            .book
            .iter()
            .map(|book| book.cancel(id, 0))
            .filter(|cancel| !cancel.is_empty());
        is_overwritten
            || self.saved.dropped.contains(id)
            || self.saved.signed.iter().any(is_own)
            || self.replacing(id).is_some()
            || cancelled.any(|cancel| {
                // The day is another one.
                let mut cancel = cancel
                    .iter()
                    .filter(|change| change.new.to_string() == "old");
                cancel.any(|change| self.saved.changes.contains(&change.into()))
            })
    }

    /// True if something else on the list changes a row.
    fn is_listed(&self, id: &str, without: Option<i64>) -> bool {
        let entries = self.saved.entries.iter();
        let mut entries = entries.filter(|entry| Some(entry.id) != without);
        let fields = [EntryField::Number, EntryField::Replaces];
        entries.any(|entry| {
            fields
                .iter()
                .any(|field| entry.draft.get(*field) == Some(id))
        }) || self.saved.dropped.contains(id)
            || self.saved.changes.iter().any(|change| change.id == id)
            || self.saved.signed.iter().any(|one| match &one.signing {
                Signing::Keeps(own) => own == id || one.draft == id,
                Signing::Becomes { replaces, .. } => {
                    one.draft == id || replaces.as_deref() == Some(id)
                }
                Signing::Cancelled => one.draft == id,
            })
    }

    /// Whether SAP has postings of the workbook's year for a number; `None`
    /// without a file of them.
    pub(crate) fn was_invoiced(&self, id: &str) -> Option<bool> {
        self.sap.as_ref().map(|_| self.invoiced.contains(id))
    }

    /// The conditions with postings of the workbook's year; `None` without a
    /// file of them.
    pub(crate) fn invoiced(&self) -> Option<&BTreeSet<String>> {
        self.sap.as_ref().map(|_| self.invoiced.as_ref())
    }

    /// Why a condition cannot get another kind yet, if it `changes`.
    pub(crate) fn kind_problem(&self, id: &str, changes: bool) -> Option<EntryProblem> {
        let is_open = changes && self.sap.is_none();
        is_open.then(|| EntryProblem::UnknownInvoices(id.to_owned()))
    }

    /// The rows whose number a new condition can keep.
    pub(crate) fn reusable(&self, entry: &SavedEntry) -> Vec<&EntryRow> {
        let Ok(book) = &self.book else {
            return Vec::new();
        };
        let rows = if self.sap.is_some() {
            book.reusable(&entry.draft, &self.invoiced)
        } else {
            // Any of them could be invoiced.
            let all = book.numbers().map(str::to_owned).collect();
            book.reusable(&entry.draft, &all)
        };
        let rows = rows.into_iter();
        rows.filter(|row| !self.is_listed(row.id(), Some(entry.id)))
            .collect()
    }

    /// Gives drafts the number of the row with exactly their name.
    pub(crate) fn reuse_numbers(&self, drafts: &mut [EntryDraft]) {
        if let Ok(book) = &self.book {
            book.reuse_numbers(drafts, |id| self.is_listed(id, None));
        }
    }

    /// The row that a new condition overwrites.
    pub(crate) fn taken_over(&self, entry: &SavedEntry) -> Option<&EntryRow> {
        self.book.as_ref().ok()?.taken_over(&entry.draft)
    }

    /// Why a signed draft cannot have a number.
    pub(crate) fn number_problem(&self, draft: &str, number: &str) -> Option<EntryProblem> {
        // A row that already had a number keeps it.
        let book = self.book.as_ref().ok().filter(|_| draft != number)?;
        let supplier = book.supplier_with(draft).unwrap_or_default();
        book.number_problem(number, &self.numbers(None, Some((number, supplier))))
    }

    /// A number for a draft that was signed, if the app can know which ones
    /// are free.
    pub(crate) fn signed_number(&self, draft: &str) -> Option<String> {
        if !draft.starts_with("Temp-") {
            return Some(draft.to_owned());
        }
        let book = self.book.as_ref().ok()?;
        // The other year's workbook or list can have it already.
        let same = self.signed_elsewhere(draft);
        if same.is_some() {
            return same;
        }
        let is_known = self.no_numbers().is_none();
        is_known.then(|| book.signed_number(draft, &self.numbers(None, None)))?
    }

    /// What the user should know before a draft is signed.
    pub(crate) fn signing_hints(&self, signed: &SignedDraft) -> Vec<EntryHint> {
        let book = self.book.as_ref();
        book.map_or_else(
            |_| Vec::new(),
            |book| book.signing_hints(signed, &self.invoiced),
        )
    }

    /// A new condition.
    pub(crate) fn entry(&self, id: i64) -> Option<&SavedEntry> {
        self.saved.entries.iter().find(|entry| entry.id == id)
    }

    /// How many new conditions of a ticket the workbook does not have yet.
    pub(crate) fn planned(&self, ticket: &str) -> usize {
        let entries = self.saved.entries.iter();
        entries
            .filter(|entry| entry.draft.get(EntryField::Ticket) == Some(ticket))
            .filter(|entry| self.status(entry) != EntryStatus::InWorkbook)
            .count()
    }

    /// A cell to change.
    pub(crate) fn change(&self, index: usize) -> Option<&PlannedChange> {
        self.saved.changes.get(index)
    }

    /// Where a cell to change is in the workbook.
    pub(crate) fn resolve(&self, plan: &PlannedChange) -> Option<CellChange> {
        self.book.as_ref().ok()?.resolve(plan)
    }

    /// The new condition for a contract's one.
    pub(crate) fn of_origin(&self, origin: &str) -> Option<i64> {
        let mut entries = self.saved.entries.iter();
        entries
            .find(|entry| entry.origin == origin)
            .map(|entry| entry.id)
    }

    /// The names of a supplier's new conditions, apart from a contract's own.
    pub(crate) fn names_of(&self, supplier: &str, origin: &str) -> impl Iterator<Item = &str> {
        let entries = self.saved.entries.iter();
        entries
            .filter(move |entry| entry.origin != origin)
            .filter(move |entry| entry.draft.get(EntryField::Supplier) == Some(supplier))
            .filter_map(|entry| entry.draft.get(EntryField::Description))
    }

    /// The new condition that replaces a row.
    pub(crate) fn replacing(&self, id: &str) -> Option<i64> {
        let mut entries = self.saved.entries.iter();
        entries
            .find(|entry| entry.draft.get(EntryField::Replaces) == Some(id))
            .map(|entry| entry.id)
    }

    /// True if all of these changes are listed.
    pub(crate) fn has_changes(&self, changes: &[CellChange]) -> bool {
        let mut changes = changes.iter().map(PlannedChange::from);
        changes.all(|change| self.saved.changes.contains(&change))
    }

    /// Every number that is used, apart from that of one new condition. A
    /// `shared` number with its supplier can be used in the other year.
    fn numbers(&self, without: Option<i64>, shared: Option<(&str, &str)>) -> Numbers {
        let book = self.book.iter().flat_map(|book| book.numbers());
        let sap = self.sap.iter().flat_map(|file| &file.postings.numbers);
        let others = self.saved.entries.iter();
        let others = others.filter(|entry| Some(entry.id) != without);
        let others = others.filter_map(|entry| entry.draft.get(EntryField::Number));
        let signed = self.saved.signed.iter();
        let signed = signed.filter_map(|one| match &one.signing {
            Signing::Becomes { number, .. } => Some(number),
            Signing::Keeps(_) | Signing::Cancelled => None,
        });
        let elsewhere = self.saved.elsewhere.iter().map(|own| &own.number);
        let known = sap.chain(&self.saved.given).chain(elsewhere);
        let other = self.other.iter().flat_map(|book| book.numbers());
        let mut numbers = Numbers::new(other.chain(known.map(String::as_str)));
        if let Some((number, supplier)) = shared
            && self.is_shared(number, supplier)
        {
            numbers.remove(number);
        }
        for own in book.chain(signed.map(String::as_str)).chain(others) {
            numbers.add(own);
        }
        numbers
    }

    /// Gives drafts a free number, if the app can know which ones are free.
    pub(crate) fn fill_numbers(&self, drafts: &mut [EntryDraft], without: Option<i64>) {
        if let (Ok(book), None) = (&self.book, self.no_numbers()) {
            let others = self.saved.entries.iter();
            let others = others.filter(|entry| Some(entry.id) != without);
            let others: Vec<_> = others.map(|entry| &entry.draft).collect();
            book.fill_numbers(drafts, &self.numbers(without, None), &others);
        }
    }

    /// What is wrong or unusual about a new condition.
    pub(crate) fn check(&self, entry: &SavedEntry) -> EntryCheck {
        let Ok(book) = &self.book else {
            return EntryCheck::default();
        };
        let get = |field| entry.draft.get(field).unwrap_or_default();
        let shared = (get(EntryField::Number), get(EntryField::Supplier));
        let mut numbers = self.numbers(Some(entry.id), Some(shared));
        let Some(row) = self.taken_over(entry) else {
            return book.check(&entry.draft, &numbers, &self.invoiced);
        };
        numbers.remove(row.id());
        let mut check = book.check(&entry.draft, &numbers, &self.invoiced);
        if self.is_listed(row.id(), Some(entry.id)) {
            let listed = EntryProblem::Listed(row.id().to_owned());
            check.problems.insert(0, listed);
        }
        let kind = entry.draft.get(EntryField::Kind).unwrap_or_default();
        let changes = book.changes_kind(row.id(), kind);
        check.problems.extend(self.kind_problem(row.id(), changes));
        check
    }

    /// How far a new condition is.
    pub(crate) fn status(&self, entry: &SavedEntry) -> EntryStatus {
        if entry.written.is_some() && entry.done {
            return EntryStatus::InWorkbook;
        }
        if entry.written.is_some() && !entry.cells.is_empty() {
            return match self.pasted(entry) {
                Some(Pasted::Same) => EntryStatus::InWorkbook,
                Some(Pasted::Differs(_)) => EntryStatus::Differs,
                Some(Pasted::Missing) | None => EntryStatus::Written,
            };
        }
        // Written before the cells were remembered.
        if entry.written.is_some() {
            let number = entry.draft.get(EntryField::Number);
            let mut numbers = self.book.iter().flat_map(|book| book.numbers());
            // An overwritten row had the number before.
            let is_open = number == entry.draft.get(EntryField::Replaces)
                && self
                    .book
                    .iter()
                    .any(|book| !book.take_over_changes(&entry.draft).is_empty());
            if !is_open && numbers.any(|own| Some(own) == number) {
                return EntryStatus::InWorkbook;
            }
            return EntryStatus::Written;
        }
        match self.check(entry).problems.len() {
            0 if entry.confirmed => EntryStatus::Ready,
            0 => EntryStatus::Unconfirmed,
            problems => EntryStatus::Unfinished(problems),
        }
    }

    /// The new conditions that can be written.
    pub(crate) fn ready(&self) -> Vec<&SavedEntry> {
        let entries = self.saved.entries.iter();
        entries
            .filter(|entry| self.status(entry) == EntryStatus::Ready)
            .collect()
    }

    /// The cells to change that the workbook has.
    pub(crate) fn changes(&self) -> Vec<CellChange> {
        let changes = self.saved.changes.iter();
        changes.filter_map(|plan| self.resolve(plan)).collect()
    }
}
