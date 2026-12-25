//! The new conditions that still have to get into the workbook.

pub(crate) mod files;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use rust_decimal::Decimal;
use soda_core::{
    CellChange, EntryBook, EntryCheck, EntryDraft, EntryField, Numbers, PlannedChange,
};
use soda_store::{SapFile, SavedEntries, SavedEntry, Store};

/// A line of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryItem {
    /// A new condition, by its position in the database.
    Entry(i64),
    /// A cell to change, by its position in the list.
    Change(usize),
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
    /// The workbook has its number.
    InWorkbook,
}

/// The new conditions and the cells to change.
#[derive(Debug, Clone)]
pub(crate) struct EntryList {
    book: Result<EntryBook, String>,
    sap: Option<SapFile>,
    /// The conditions with postings of the workbook's year.
    invoiced: BTreeSet<String>,
    saved: SavedEntries,
}

impl EntryList {
    /// Reads what is saved. Changes that the workbook already has are
    /// forgotten.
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
            book,
            sap,
            invoiced,
            saved: store.entries()?,
        };
        let is_done = |plan: &&PlannedChange| {
            let change = list.resolve(plan);
            change.is_some_and(|change| change.old == change.new)
        };
        let done: Vec<PlannedChange> = list.saved.changes.iter().filter(is_done).cloned().collect();
        if !done.is_empty() {
            store.remove_entry_changes(&done)?;
            list.saved = store.entries()?;
        }
        Ok(list)
    }

    /// Takes over what the database has after a change.
    pub(crate) fn set_saved(&mut self, saved: SavedEntries) {
        self.saved = saved;
    }

    /// What the workbook knows, or why it cannot be used.
    pub(crate) fn book(&self) -> Result<&EntryBook, &str> {
        self.book.as_ref().map_err(String::as_str)
    }

    /// Why no free number can be suggested.
    pub(crate) fn no_numbers(&self) -> Option<&'static str> {
        match &self.sap {
            None => Some(
                "Load the SAP postings on the first page to get free numbers: some numbers are \
                 only used there.",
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
        entries
            .map(|entry| EntryItem::Entry(entry.id))
            .chain(changes.map(EntryItem::Change))
            .collect()
    }

    /// A new condition.
    pub(crate) fn entry(&self, id: i64) -> Option<&SavedEntry> {
        self.saved.entries.iter().find(|entry| entry.id == id)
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

    /// Every number that is used, apart from that of one new condition.
    fn numbers(&self, without: Option<i64>) -> Numbers {
        let book = self.book.iter().flat_map(EntryBook::numbers);
        let sap = self.sap.iter().flat_map(|file| &file.postings.numbers);
        let others = self.saved.entries.iter();
        let others = others.filter(|entry| Some(entry.id) != without);
        let others = others.filter_map(|entry| entry.draft.get(EntryField::Number));
        let known = sap.chain(&self.saved.given).map(String::as_str);
        Numbers::new(book.chain(known).chain(others))
    }

    /// Gives drafts a free number, if the app can know which ones are free.
    pub(crate) fn fill_numbers(&self, drafts: &mut [EntryDraft], without: Option<i64>) {
        if let (Ok(book), None) = (&self.book, self.no_numbers()) {
            book.fill_numbers(drafts, &self.numbers(without));
        }
    }

    /// What is wrong or unusual about a new condition.
    pub(crate) fn check(&self, entry: &SavedEntry) -> EntryCheck {
        self.book.as_ref().map_or_else(
            |_| EntryCheck::default(),
            |book| book.check(&entry.draft, &self.numbers(Some(entry.id)), &self.invoiced),
        )
    }

    /// How far a new condition is.
    pub(crate) fn status(&self, entry: &SavedEntry) -> EntryStatus {
        if entry.written.is_some() {
            let number = entry.draft.get(EntryField::Number);
            let mut numbers = self.book.iter().flat_map(EntryBook::numbers);
            if numbers.any(|own| Some(own) == number) {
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
