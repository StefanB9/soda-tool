//! Existing numbers that a new condition can take over. Every number has one
//! row, so its row is overwritten and none is added.

use std::collections::{BTreeMap, BTreeSet};

use super::{CellChange, EntryBook, EntryCell, EntryDraft, EntryField, EntryRow, change::old_cell};
use crate::contract::{day_of, plain};

/// True if a one-off is for another day than a row. Such a row is another
/// agreement, whatever its name.
pub(super) fn have_other_days(due: &str, row: &EntryRow) -> bool {
    let both = (day_of(due), day_of(row.get(EntryField::Due)));
    matches!(both, (Some(due), Some(own)) if due != own)
}

fn has_name(draft: &EntryDraft, row: &EntryRow) -> bool {
    let name = draft.get(EntryField::Description).map(plain);
    name.is_some_and(|name| !name.is_empty() && name == plain(row.get(EntryField::Description)))
        && !have_other_days(draft.get(EntryField::Due).unwrap_or_default(), row)
}

impl EntryBook {
    /// The row that a draft overwrites: the one of its supplier that has its
    /// number.
    pub fn taken_over(&self, draft: &EntryDraft) -> Option<&EntryRow> {
        let row = self.row_with(draft.get(EntryField::Number)?)?;
        let is_own = draft.is(EntryField::Supplier, row.get(EntryField::Supplier));
        is_own.then_some(row)
    }

    /// True if a draft can take over a row's number: it has exactly its name,
    /// or nothing is `invoiced` for the number in the workbook's year.
    pub(super) fn can_take_over(
        draft: &EntryDraft,
        row: &EntryRow,
        invoiced: &BTreeSet<String>,
    ) -> bool {
        has_name(draft, row) || !invoiced.contains(row.id())
    }

    /// The rows of the draft's supplier that a draft can overwrite, those with
    /// exactly its name first. Unsigned conditions only take those of drafts.
    pub fn reusable(&self, draft: &EntryDraft, invoiced: &BTreeSet<String>) -> Vec<&EntryRow> {
        let supplier = draft.get(EntryField::Supplier).unwrap_or_default();
        let is_unsigned = draft.is(EntryField::Signed, "no");
        let rows = self.rows_of(supplier);
        let rows = rows.filter(|row| !row.id().is_empty() && row.has_draft_number() == is_unsigned);
        let mut rows: Vec<&EntryRow> = rows
            .filter(|row| Self::can_take_over(draft, row, invoiced))
            .collect();
        rows.sort_by_key(|row| !has_name(draft, row));
        rows
    }

    /// Gives signed drafts without a number that of the row with exactly their
    /// name, unless the row `is_taken` or there are several. Drafts that
    /// replace a row are left out: they get a new number. So are one-offs with
    /// a day, because each agreement has its own number.
    pub fn reuse_numbers(&self, drafts: &mut [EntryDraft], is_taken: impl Fn(&str) -> bool) {
        let mut given = BTreeSet::new();
        for draft in drafts {
            let is_open = |field| draft.get(field).is_none_or(str::is_empty);
            if !is_open(EntryField::Number)
                || !is_open(EntryField::Replaces)
                || !is_open(EntryField::Due)
                || !draft.is(EntryField::Signed, "yes")
            {
                continue;
            }
            let rows = self.rows_of(draft.get(EntryField::Supplier).unwrap_or_default());
            let named = rows.filter(|row| !row.has_draft_number() && has_name(draft, row));
            // One that was cancelled only matters if it is the only one.
            let (active, old): (Vec<_>, Vec<_>) = named.partition(|row| self.counts(row));
            let rows = if active.is_empty() { old } else { active };
            let [row] = rows.as_slice() else {
                continue;
            };
            let id = row.id().to_owned();
            if !id.is_empty() && !is_taken(&id) && given.insert(id.clone()) {
                draft.set(EntryField::Number, &id);
                draft.set(EntryField::Replaces, &id);
            }
        }
    }

    /// What a draft's cells do to the row that it overwrites: those to paste
    /// and those that the new terms leave empty.
    pub(super) fn overwrite(
        &self,
        draft: &EntryDraft,
        row: &EntryRow,
        mut cells: BTreeMap<u32, EntryCell>,
    ) -> (BTreeMap<u32, EntryCell>, Vec<CellChange>) {
        let columns = &self.columns;
        // Without a new ticket the old one still says where it came from.
        let mut kept: BTreeSet<u32> = cells.keys().copied().collect();
        kept.extend(columns.plain.get(&EntryField::Ticket));
        // The mark belongs to the figures, and those stay.
        let mut fields = [EntryField::Source, EntryField::Identifier].into_iter();
        if fields.all(|field| draft.get(field).unwrap_or_default() == row.get(field)) {
            cells.remove(&columns.marker);
            kept.insert(columns.marker);
        }
        // A number that is only written as a text stays a number.
        cells.retain(|column, new| {
            let old = old_cell(row.values.get(column), new);
            old == *new || old.to_string() != new.to_string()
        });
        let empty: BTreeSet<u32> = columns.all().collect();
        let empty = empty
            .into_iter()
            .filter(|column| !kept.contains(column) && !self.formulas.contains(column))
            .map(|column| (column, EntryCell::Empty));
        (cells, self.changed(row, empty.collect()))
    }

    /// The cells that differ from a draft in the row that it overwrites. There
    /// are none once it was pasted.
    pub fn take_over_changes(&self, draft: &EntryDraft) -> Vec<CellChange> {
        let (Some(row), Ok(cells)) = (self.taken_over(draft), self.cells(draft, 0)) else {
            return Vec::new();
        };
        let (cells, mut changes) = self.overwrite(draft, row, cells);
        changes.extend(self.changed(row, cells.into_iter().collect()));
        // A draft's day says when it was entered.
        changes.retain(|change| {
            let are_days = matches!(
                (&change.old, &change.new),
                (EntryCell::Day(_), EntryCell::Day(_))
            );
            change.column != self.columns.excluded || !are_days
        });
        changes.sort_by_key(|change| change.column);
        changes
    }
}
