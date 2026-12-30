//! Conditions that change between price reduction and service. They keep their
//! number, but what was invoiced so far has to be cancelled.

use std::collections::BTreeSet;

use super::{
    EntryBook, EntryCell, EntryField, EntryRow, SignedDraft, Signing, prefill::term_values,
};
use crate::contract::{Contract, ContractTerm};

const REDUCTION: &str = "Purchase Price Reduction";
const SERVICE: &str = "Service";
/// What a comment says about the invoices of the kind before.
const NOTES: [(&str, &str); 2] = [(REDUCTION, "Cancel PPR"), (SERVICE, "Cancel Service")];

/// Why a cell gets this note, if it does.
pub(super) fn why_noted(cell: &EntryCell) -> Option<&'static str> {
    let text = cell.to_string();
    NOTES
        .iter()
        .any(|(_, note)| text.ends_with(note))
        .then_some("It was already invoiced as the other kind")
}

/// The note about a row that gets another kind.
fn note(row: &EntryRow, kind: &str) -> Option<&'static str> {
    let is = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b);
    let old = row.get(EntryField::Kind);
    // Nothing is invoiced for a draft.
    let is_known = !row.has_draft_number() && NOTES.iter().any(|(own, _)| is(kind, own));
    let (own, note) = NOTES.iter().find(|(own, _)| is(old, own))?;
    (is_known && !is(kind, own)).then_some(note)
}

impl EntryBook {
    /// The comment that `row` needs if the condition `old`, which is
    /// `invoiced`, becomes another kind.
    pub(super) fn kind_note(
        &self,
        old: &EntryRow,
        row: &EntryRow,
        kind: &str,
        invoiced: Option<&BTreeSet<String>>,
    ) -> Option<(u32, EntryCell)> {
        let note =
            note(old, kind).filter(|_| invoiced.is_some_and(|own| own.contains(old.id())))?;
        let column = self.columns.remark?;
        let before = row.word(column);
        let text = if before.is_empty() {
            note.to_owned()
        } else if before.contains(note) {
            return None;
        } else {
            format!("{before}, {note}")
        };
        Some((column, EntryCell::Text(text)))
    }

    /// The row whose number a signed draft gets, and the draft's kind.
    pub(super) fn signed_kind<'a>(
        &'a self,
        signed: &SignedDraft,
        contract: Option<(&Contract, &ContractTerm)>,
    ) -> Option<(&'a EntryRow, String)> {
        let Signing::Keeps(id) = &signed.signing else {
            return None;
        };
        let draft = self.row_with(&signed.draft)?;
        let says = contract.map_or_else(Vec::new, |(contract, term)| term_values(contract, term));
        let mut says = says
            .into_iter()
            .filter(|(field, _)| *field == EntryField::Kind);
        let kind = says.next().map(|(_, kind)| kind);
        let kind = kind.unwrap_or_else(|| draft.get(EntryField::Kind).to_owned());
        Some((self.row_with(id)?, kind))
    }

    /// True if a condition with a number of its own gets another kind.
    pub fn changes_kind(&self, id: &str, kind: &str) -> bool {
        let row = self.row_with(id);
        row.is_some_and(|row| note(row, kind).is_some())
    }

    /// True if a signed draft makes a condition another kind.
    pub fn signs_other_kind(
        &self,
        signed: &SignedDraft,
        contract: Option<(&Contract, &ContractTerm)>,
    ) -> bool {
        let own = self.signed_kind(signed, contract);
        own.is_some_and(|(row, kind)| note(row, &kind).is_some())
    }
}
