//! Conditions that belong into the workbooks of two years.

use super::{EntryBook, EntryDraft, EntryField};
use crate::{
    calendar::{date, day, day_text, last_day},
    check::head_row,
    contract::{Contract, day_of, plain},
    headers::Headers,
    layout::Grid,
};

/// The year of a workbook, from the headers of its conditions.
pub fn read_workbook_year(conditions: &impl Grid) -> Option<u16> {
    let head = head_row(conditions).ok()?;
    Headers::read(conditions, head).latest_year("Base").ok()
}

/// The same day in another year; the last of February stays the last one.
pub(super) fn moved(text: &str, years: i32) -> Option<String> {
    let (year, month, own) = date(day_of(text)?)?;
    let moved = u16::try_from(i32::from(year) + years).ok()?;
    let is_last = month == 2 && day(year, month, own) == last_day(year, month);
    let new = if is_last {
        last_day(moved, month)
    } else {
        day(moved, month, own)
    };
    new.map(day_text)
}

impl EntryBook {
    /// A draft for this workbook as the workbook of another year needs it:
    /// with the same number and contract year. Its period is the part of that
    /// year in which the `contract` is valid if it is that here as well, and
    /// otherwise the same one in the other year.
    pub fn draft_for(
        &self,
        other: &Self,
        draft: &EntryDraft,
        contract: Option<&Contract>,
    ) -> EntryDraft {
        let mut new = draft.clone();
        let years = i32::from(other.year()) - i32::from(self.year());
        for field in [EntryField::From, EntryField::Until, EntryField::Due] {
            if let Some(text) = draft.get(field).and_then(|text| moved(text, years)) {
                new.set(field, &text);
            }
        }
        if let Some(contract) = contract {
            let (from, until) = self.period(contract);
            if draft.is(EntryField::From, &from) && draft.is(EntryField::Until, &until) {
                let (from, until) = other.period(contract);
                new.set(EntryField::From, &from);
                new.set(EntryField::Until, &until);
            }
        }
        // The row it replaces can belong to another supplier there.
        if let Some(id) = draft.get(EntryField::Replaces) {
            let is_own = other
                .row_with(id)
                .is_some_and(|row| draft.is(EntryField::Supplier, row.get(EntryField::Supplier)));
            if !is_own {
                new.clear(EntryField::Replaces);
            }
        }
        new
    }

    /// The number that a supplier's condition with exactly this name has here;
    /// `None` if there is none or more than one.
    pub fn number_named(&self, supplier: &str, name: &str) -> Option<&str> {
        let name = plain(name);
        let mut rows = self
            .signed_rows(supplier)
            .filter(|row| !name.is_empty() && plain(row.get(EntryField::Description)) == name);
        let row = rows.next()?;
        rows.next().is_none().then(|| row.id())
    }

    /// The number of a supplier's draft with exactly this name.
    pub fn draft_named(&self, supplier: &str, name: &str) -> Option<&str> {
        let name = plain(name);
        let mut rows = self.drafts().filter(|row| {
            row.get(EntryField::Supplier) == supplier
                && plain(row.get(EntryField::Description)) == name
        });
        let row = rows.next()?;
        rows.next().is_none().then(|| row.id())
    }

    /// True if a ticket has rows here.
    pub fn has_ticket(&self, key: &str) -> bool {
        let mut rows = self.rows.iter();
        rows.any(|row| row.get(EntryField::Ticket) == key)
    }

    /// The supplier that a number belongs to.
    pub fn supplier_with(&self, id: &str) -> Option<&str> {
        self.row_with(id).map(|row| row.get(EntryField::Supplier))
    }
}

impl Contract {
    /// True if it is about a year: some of its invoice dates or its term are
    /// in it, or it goes on until then. `None` if it does not say.
    pub fn is_for(&self, year: u16) -> Option<bool> {
        let of = |day: Option<u32>| day.and_then(date).map(|(year, ..)| year);
        let mut dates = self
            .terms
            .iter()
            .filter_map(|term| of(term.once.as_ref()?.due))
            .peekable();
        if dates.peek().is_some() {
            return Some(dates.any(|own| own == year));
        }
        let (from, until) = (of(self.from)?, of(self.until)?);
        Some(from <= year && (self.extended || year <= until))
    }
}
