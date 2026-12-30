//! Rows of the workbook that a new contract takes the place of.

use std::collections::BTreeSet;

use super::{
    CellChange, EntryBook, EntryCell, EntryField, EntryHint, EntryRow, SignedDraft, Signing,
};
use crate::contract::plain;

/// The status of a row that a draft may replace.
const IMPROBABLE: &str = "improbable";

/// Why a cell gets this status, if it does.
pub(super) fn why_status(cell: &EntryCell) -> Option<&'static str> {
    if cell.is(IMPROBABLE) {
        Some("A draft takes its place until it is signed")
    } else if cell.is("certain") {
        Some("The draft was cancelled, so it counts again")
    } else {
        None
    }
}

impl EntryRow {
    /// True if it goes on every year. "One-off" only says that it is invoiced
    /// once a year.
    pub fn is_permanent(&self) -> bool {
        self.get(EntryField::Validity) == "permanent"
    }
}

impl EntryBook {
    fn has_improbable(&self, row: &EntryRow) -> bool {
        row.word(self.columns.agreement) == IMPROBABLE
    }

    /// True if a row does not count while there is a draft.
    pub fn is_improbable(&self, id: &str) -> bool {
        let mut rows = self.rows.iter().filter(|row| row.id() == id);
        rows.any(|row| self.has_improbable(row))
    }

    /// The signed rows of a supplier that count.
    pub fn counting(&self, supplier: &str) -> Vec<&EntryRow> {
        let rows = self.signed_rows(supplier);
        rows.filter(|row| self.counts(row)).collect()
    }

    /// The signed rows of a supplier that do not count while there is a draft.
    pub fn improbable(&self, supplier: &str) -> Vec<&EntryRow> {
        let rows = self.signed_rows(supplier);
        rows.filter(|row| self.has_improbable(row)).collect()
    }

    /// A supplier's signed rows that no draft has the name of. They also show
    /// up while they are improbable.
    pub fn dropped(&self, supplier: &str) -> Vec<&EntryRow> {
        let name = |row: &EntryRow| plain(row.get(EntryField::Description));
        let drafts = self.rows_of(supplier).filter(|row| self.is_draft(row));
        let drafts: BTreeSet<String> = drafts.map(name).collect();
        let rows = self.signed_rows(supplier);
        rows.filter(|row| self.counts(row) || self.has_improbable(row))
            .filter(|row| !drafts.contains(&name(row)))
            .collect()
    }

    fn set_status(&self, id: &str, status: &str) -> Vec<CellChange> {
        let cell = EntryCell::Text(status.to_owned());
        self.row_with(id).map_or_else(Vec::new, |row| {
            self.changed(row, vec![(self.columns.agreement, cell)])
        })
    }

    /// The cell that keeps a row from counting next to a draft.
    pub fn make_improbable(&self, id: &str) -> Vec<CellChange> {
        self.set_status(id, IMPROBABLE)
    }

    /// The cell that makes a row count again after its draft was cancelled.
    pub fn count_again(&self, id: &str) -> Vec<CellChange> {
        self.set_status(id, "certain")
    }

    /// How many rows have a number. It is two for a while if a draft gets the
    /// number of the row that it replaces.
    pub fn rows_with(&self, id: &str) -> usize {
        self.numbers().filter(|own| *own == id).count()
    }

    /// The row that is deleted because of a signed or cancelled draft; `None`
    /// if there is none or it is not clear.
    pub(super) fn deleted_by(&self, signed: &SignedDraft) -> Option<&EntryRow> {
        let draft = self.row_with(&signed.draft);
        match &signed.signing {
            Signing::Cancelled => draft,
            Signing::Becomes { .. } => None,
            Signing::Keeps(id) if draft.is_some() => self.row_with(id),
            // The draft has the number already.
            Signing::Keeps(id) => {
                let mut rows = self.rows.iter();
                let is_old = |row: &&EntryRow| row.id() == id && !self.counts(row);
                rows.find(is_old).filter(|_| self.rows_with(id) > 1)
            }
        }
    }

    /// What the user should know before a row is deleted.
    pub fn deletion_hints(&self, id: &str) -> Vec<EntryHint> {
        let row = self.row_with(id);
        row.and_then(|row| self.in_use(row)).into_iter().collect()
    }

    pub(super) fn in_use(&self, row: &EntryRow) -> Option<EntryHint> {
        let cells = self.uses.get(&row.row)?;
        Some(EntryHint::RowInUse(row.row, cells.clone()))
    }

    /// What somebody typed only in the old row, in columns that the app does
    /// not fill.
    pub(super) fn only_there(&self, old: &EntryRow, new: &EntryRow) -> Option<EntryHint> {
        let known: BTreeSet<u32> = self.columns.all().collect();
        let others = old.values.keys().filter(|column| !known.contains(column));
        let lost: Vec<(String, String)> = others
            .filter(|column| !old.word(**column).is_empty() && new.word(**column).is_empty())
            .map(|column| (self.header(*column), old.word(*column)))
            .collect();
        (!lost.is_empty()).then_some(EntryHint::OnlyInOldRow(old.row, lost))
    }
}
