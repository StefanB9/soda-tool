//! New conditions for the workbooks of two years.

use std::{collections::BTreeSet, sync::Arc};

use anyhow::Result;
use soda_core::{Contract, EntryBook, EntryDraft, EntryField};
use soda_store::Store;

use super::EntryList;

impl EntryList {
    /// Reads what is saved for one or two workbooks, in their order. Each list
    /// knows the numbers of the other workbook.
    pub(crate) fn open_all(
        books: Vec<Result<EntryBook, String>>,
        store: &mut Store,
    ) -> Result<Vec<Self>> {
        let mut lists = books
            .into_iter()
            .map(|book| Self::open(book, store))
            .collect::<Result<Vec<_>>>()?;
        if let [first, second] = lists.as_mut_slice() {
            first.other = second.book.as_ref().ok().map(Arc::clone);
            second.other = first.book.as_ref().ok().map(Arc::clone);
            // The second one can have forgotten something.
            first.saved = store.entries(first.year())?;
        }
        Ok(lists)
    }

    /// The workbook's year; 0 if it cannot be used.
    pub(crate) fn year(&self) -> u16 {
        self.book.as_ref().map_or(0, |book| book.year())
    }

    /// The supplier of a draft in the other workbook, and its name.
    fn other_draft(&self, id: &str) -> Option<(&str, &str)> {
        let mut drafts = self.other.iter().flat_map(|book| book.drafts());
        let row = drafts.find(|row| row.id() == id)?;
        Some((
            row.get(EntryField::Supplier),
            row.get(EntryField::Description),
        ))
    }

    /// True if a number belongs to this supplier wherever another year uses
    /// it.
    pub(super) fn is_shared(&self, number: &str, supplier: &str) -> bool {
        let other = self.other.iter();
        let other = other.filter_map(|book| book.supplier_with(number));
        let listed = self.saved.elsewhere.iter();
        let listed = listed.filter(|own| own.number == number).map(|own| {
            let draft = own.draft.as_deref();
            // Without its workbook nobody knows whose draft it was.
            draft.map_or(own.supplier.as_str(), |draft| {
                self.other_draft(draft).map_or("", |(supplier, _)| supplier)
            })
        });
        let owners: BTreeSet<&str> = other.chain(listed).collect();
        !supplier.is_empty() && owners.len() == 1 && owners.contains(supplier)
    }

    /// The number that the same condition has in the other year, if it can be
    /// used here too.
    fn number_elsewhere(&self, supplier: &str, name: &str, is_draft: bool) -> Option<String> {
        let other = self.other.iter().filter_map(|book| {
            if is_draft {
                book.draft_named(supplier, name)
            } else {
                book.number_named(supplier, name)
            }
        });
        let is_same = |own: &str, other: &str| own.trim().to_lowercase() == other.to_lowercase();
        let listed = self.saved.elsewhere.iter().filter(|own| {
            let draft = own.draft.as_deref();
            let (owner, its_name) = match draft {
                Some(draft) => self.other_draft(draft).unwrap_or_default(),
                None => (own.supplier.as_str(), own.name.as_str()),
            };
            owner == supplier && is_same(its_name, name.trim())
        });
        let listed = listed.map(|own| own.number.as_str());
        let numbers: BTreeSet<&str> = other
            .chain(listed)
            .filter(|number| number.starts_with("Temp-") == is_draft)
            .collect();
        let mut numbers = numbers.into_iter();
        let number = numbers.next().filter(|_| numbers.next().is_none())?;
        let is_free = !self.numbers(None, Some((number, supplier))).has(number);
        is_free.then(|| number.to_owned())
    }

    /// The number that a draft got or gets in the other year.
    pub(super) fn signed_elsewhere(&self, draft: &str) -> Option<String> {
        let mut drafts = self.book.iter().flat_map(|book| book.drafts());
        let row = drafts.find(|row| row.id() == draft)?;
        let supplier = row.get(EntryField::Supplier);
        self.number_elsewhere(supplier, row.get(EntryField::Description), false)
    }

    /// Gives drafts the number that the same condition has in the other year.
    pub(crate) fn share_numbers(&self, drafts: &mut [EntryDraft]) {
        for draft in drafts {
            let get = |field| draft.get(field).unwrap_or_default();
            // Each agreement with a day has its own number.
            if !get(EntryField::Number).is_empty() || !get(EntryField::Due).is_empty() {
                continue;
            }
            let (supplier, name) = (get(EntryField::Supplier), get(EntryField::Description));
            let is_draft = get(EntryField::Signed) == "no";
            if supplier.is_empty() || name.trim().is_empty() {
                continue;
            }
            if let Some(number) = self.number_elsewhere(supplier, name, is_draft) {
                draft.set(EntryField::Number, &number);
            }
        }
    }

    /// The same conditions for the other year's list. They keep their numbers
    /// unless another supplier has them there.
    pub(crate) fn drafts_for(
        &self,
        other: &Self,
        drafts: &[EntryDraft],
        contract: Option<&Contract>,
    ) -> Vec<EntryDraft> {
        let (Ok(own), Ok(book)) = (&self.book, &other.book) else {
            return Vec::new();
        };
        let mut new: Vec<EntryDraft> = drafts
            .iter()
            .map(|draft| own.draft_for(book, draft, contract))
            .collect();
        for draft in &mut new {
            let number = draft.get(EntryField::Number).unwrap_or_default();
            let owner = book.supplier_with(number);
            if owner.is_some() && owner != draft.get(EntryField::Supplier) {
                draft.clear(EntryField::Number);
            }
        }
        if other.no_numbers().is_none() {
            let mut numbers = other.numbers(None, None);
            for number in drafts.iter().filter_map(|one| one.get(EntryField::Number)) {
                numbers.add(number);
            }
            let listed = other.saved.entries.iter();
            let listed: Vec<_> = listed.map(|entry| &entry.draft).collect();
            book.fill_numbers(&mut new, &numbers, &listed);
        }
        new
    }

    /// True if the list has a condition with a number or from a contract's
    /// condition.
    pub(crate) fn has_entry(&self, origin: &str, number: Option<&str>) -> bool {
        let entries = self.saved.entries.iter();
        let mut entries = entries.filter(|entry| {
            let own = entry.draft.get(EntryField::Number);
            (!origin.is_empty() && entry.origin == origin) || (number.is_some() && own == number)
        });
        entries.next().is_some()
    }
}
