//! Drafts of the workbook that were signed.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    CellChange, EntryBook, EntryCell, EntryDraft, EntryField, EntryHint, EntryProblem, EntryRow,
    Numbers, change::old_cell, day_text, prefill::term_values, reuse::have_other_days,
};
use crate::{
    calculate::{Level, Unit},
    check::is_active,
    contract::{Contract, ContractTerm, Offer, mentions, plain, same_name},
    layout::Value,
};

/// What becomes of a draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signing {
    /// The signed row with this number takes over its terms, and the draft's
    /// row is deleted.
    Keeps(String),
    /// The draft's row counts from now on.
    Becomes {
        /// Its number.
        number: String,
        /// The number of the row that it replaces.
        replaces: Option<String>,
    },
    /// It was never signed: its row is deleted.
    Cancelled,
}

/// A draft of the workbook that was signed or cancelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedDraft {
    /// The draft's number.
    pub draft: String,
    /// What becomes of it.
    pub signing: Signing,
}

impl EntryRow {
    /// The condition's number.
    pub fn id(&self) -> &str {
        self.get(EntryField::Number)
    }

    fn is_unsigned(&self) -> bool {
        self.get(EntryField::Signed) == "no"
    }

    /// A cell's text.
    fn word(&self, column: u32) -> String {
        old_cell(self.values.get(&column), &EntryCell::Empty).to_string()
    }

    pub(super) fn has_draft_number(&self) -> bool {
        self.id().starts_with("Temp-")
    }
}

impl EntryBook {
    fn is_draft(&self, row: &EntryRow) -> bool {
        // Signed rows with a draft's number that do not count are only there
        // to calculate something.
        let is_forgotten = || row.has_draft_number() && self.counts(row);
        !row.id().is_empty() && (row.is_unsigned() || is_forgotten())
    }

    pub(super) fn counts(&self, row: &EntryRow) -> bool {
        let agreement = row.word(self.columns.agreement);
        is_active(&agreement, &row.word(self.columns.excluded))
    }

    /// The rows that are not signed, and those that are and still have a
    /// draft's number.
    pub fn drafts(&self) -> impl Iterator<Item = &EntryRow> {
        self.rows.iter().filter(|row| self.is_draft(row))
    }

    /// The signed rows of a supplier that were not cancelled.
    pub fn signed_rows(&self, supplier: &str) -> impl Iterator<Item = &EntryRow> {
        self.rows_of(supplier).filter(|row| {
            let is_old = row.word(self.columns.agreement) == "old";
            !row.id().is_empty() && !is_old && !row.is_unsigned() && !row.has_draft_number()
        })
    }

    /// The signed rows with exactly a draft's name.
    pub fn same_named(&self, draft: &str) -> Vec<&EntryRow> {
        let Some(draft) = self.row_with(draft) else {
            return Vec::new();
        };
        let name = plain(draft.get(EntryField::Description));
        self.signed_rows(draft.get(EntryField::Supplier))
            .filter(|row| row.id() != draft.id())
            .filter(|row| plain(row.get(EntryField::Description)) == name)
            .filter(|row| !have_other_days(draft.get(EntryField::Due), row))
            .collect()
    }

    /// The signed rows whose names mean the same as a draft's, but are written
    /// in another way.
    pub fn similar_named(&self, draft: &str) -> Vec<&EntryRow> {
        let same = self.same_named(draft);
        let Some(draft) = self.row_with(draft) else {
            return Vec::new();
        };
        let name = draft.get(EntryField::Description);
        self.signed_rows(draft.get(EntryField::Supplier))
            .filter(|row| row.id() != draft.id() && !same.contains(row))
            .filter(|row| same_name(name, row.get(EntryField::Description)))
            .filter(|row| !have_other_days(draft.get(EntryField::Due), row))
            .collect()
    }

    /// A supplier's signed rows that count and have no draft of that name.
    pub fn unmatched(&self, supplier: &str) -> Vec<&EntryRow> {
        let name = |row: &EntryRow| plain(row.get(EntryField::Description));
        let drafts = self.rows_of(supplier).filter(|row| self.is_draft(row));
        let drafts: BTreeSet<String> = drafts.map(name).collect();
        self.signed_rows(supplier)
            .filter(|row| self.counts(row) && !drafts.contains(&name(row)))
            .collect()
    }

    /// What a row grants; `None` if that cannot be said.
    pub fn grants(&self, id: &str) -> Option<Offer> {
        let row = self.row_with(id)?;
        let unit = |column| match row.word(column).as_str() {
            "in %" => Unit::Percent,
            _ => Unit::Amount,
        };
        let number = |column| match row.values.get(&column) {
            Some(Value::Number(number)) => Some(number.round_dp(6).normalize()),
            _ => None,
        };
        let levels = self.columns.levels.iter();
        let levels: Vec<Level> = levels
            .filter_map(|(from, discount)| {
                Some(Level {
                    from: number(*from).unwrap_or_default(),
                    discount: number(*discount)?,
                })
            })
            .collect();
        match (unit(self.columns.discount_in), levels.as_slice()) {
            (_, []) => None,
            (Unit::Percent, [level]) if level.from.is_zero() => Some(Offer::Share(level.discount)),
            (Unit::Amount, [level]) if level.from.is_zero() => Some(Offer::Amount(level.discount)),
            (Unit::Percent, _) => Some(Offer::Levels {
                levels_in: unit(self.columns.levels_in),
                levels,
            }),
            (Unit::Amount, _) => None,
        }
    }

    /// The only condition of a contract that a draft can be.
    pub fn term_of<'a>(&self, draft: &str, contract: &'a Contract) -> Option<&'a ContractTerm> {
        let row = self.row_with(draft)?;
        let due = contract.supplement.as_ref().and_then(|own| own.due);
        if due.is_some_and(|due| have_other_days(&day_text(due), row)) {
            return None;
        }
        let name = row.get(EntryField::Description);
        let is_same = |term: &&ContractTerm| match &term.range {
            Some(range) => {
                same_name(name, &format!("{} - {range}", term.name))
                    || (same_name(name, &term.name) && mentions(name, range))
            }
            None => same_name(name, &term.name),
        };
        let mut terms = contract.terms.iter().filter(is_same);
        terms.next().filter(|_| terms.next().is_none())
    }

    fn term_cells(&self, contract: &Contract, term: &ContractTerm) -> BTreeMap<u32, EntryCell> {
        let values = term_values(contract, term).into_iter();
        let cells = values.filter_map(|(field, text)| self.cells_of(field, &text, 0).ok());
        cells.flatten().collect()
    }

    /// The cells of a draft's row that the signed contract says otherwise.
    pub fn changed_since_draft(
        &self,
        draft: &str,
        contract: &Contract,
        term: &ContractTerm,
    ) -> Vec<CellChange> {
        self.row_with(draft).map_or_else(Vec::new, |row| {
            self.changed(row, self.term_cells(contract, term).into_iter().collect())
        })
    }

    /// The cells of a draft's row that belong into the signed row. Its terms
    /// clear cells too; the signed row keeps everything else that the draft
    /// does not say.
    fn copied(&self, draft: &EntryRow) -> BTreeMap<u32, EntryCell> {
        let columns = &self.columns;
        let of = |field| columns.plain.get(&field).copied();
        let own = [
            EntryField::Number,
            EntryField::Supplier,
            EntryField::Description,
            EntryField::Signed,
        ];
        let own = own.into_iter().filter_map(of);
        let own: BTreeSet<u32> = own
            .chain([
                columns.agreed,
                columns.agreement,
                columns.excluded,
                columns.comment,
            ])
            .collect();
        let (froms, discounts): (Vec<u32>, Vec<u32>) = columns.levels.iter().copied().unzip();
        let has_terms = discounts
            .iter()
            .any(|column| !draft.word(*column).is_empty());
        let mut cells = BTreeMap::new();
        for (column, value) in &draft.values {
            if own.contains(column) || matches!(value, Value::Error(_) | Value::Other) {
                continue;
            }
            let cell = old_cell(Some(value), &self.kind(draft, *column));
            let is_term = froms.contains(column)
                || discounts.contains(column)
                || of(EntryField::Due) == Some(*column);
            if cell != EntryCell::Empty || (is_term && has_terms) {
                cells.insert(*column, cell);
            }
        }
        cells
    }

    /// The cells that change because a draft was signed. What the signed
    /// contract says counts more than the draft; `day` is when a row is
    /// cancelled.
    pub fn sign(
        &self,
        signed: &SignedDraft,
        contract: Option<(&Contract, &ContractTerm)>,
        day: u32,
    ) -> Vec<CellChange> {
        let Some(draft) = self.row_with(&signed.draft) else {
            return Vec::new();
        };
        let mut cells = BTreeMap::new();
        let mut cancelled = Vec::new();
        let row = match &signed.signing {
            Signing::Keeps(id) => {
                cells.extend(self.copied(draft));
                let Some(row) = self.row_with(id) else {
                    return Vec::new();
                };
                let name = draft.get(EntryField::Description);
                if !same_name(name, row.get(EntryField::Description)) {
                    let name = self.cells_of(EntryField::Description, name, 0);
                    cells.extend(name.unwrap_or_default());
                }
                row
            }
            Signing::Becomes { number, replaces } => {
                cells.insert(self.columns.id, EntryCell::Text(number.clone()));
                if let Some(replaced) = replaces {
                    cancelled = self.cancel(replaced, day);
                }
                draft
            }
            Signing::Cancelled => return Vec::new(),
        };
        if let Some((contract, term)) = contract {
            cells.extend(self.term_cells(contract, term));
        }
        cells.extend(
            self.cells_of(EntryField::Signed, "yes", 0)
                .unwrap_or_default(),
        );
        let mut changes = self.changed(row, cells.into_iter().collect());
        changes.append(&mut cancelled);
        changes
    }

    /// What the user should know before a draft is signed. `invoiced` are the
    /// conditions with postings of the workbook's year.
    pub fn signing_hints(
        &self,
        signed: &SignedDraft,
        invoiced: &BTreeSet<String>,
    ) -> Vec<EntryHint> {
        let used = || {
            let row = self.row_with(&signed.draft)?;
            let cells = self.uses.get(&row.row)?;
            Some(EntryHint::RowInUse(row.row, cells.clone()))
        };
        match &signed.signing {
            Signing::Keeps(id) => {
                let new_terms = invoiced.get(id).cloned().map(EntryHint::NewTerms);
                new_terms.into_iter().chain(used()).collect()
            }
            Signing::Cancelled => used().into_iter().collect(),
            Signing::Becomes { replaces, .. } => {
                let replaced = replaces.iter().filter(|id| invoiced.contains(*id));
                replaced.cloned().map(EntryHint::Invoiced).collect()
            }
        }
    }

    /// Why a signed condition cannot have a number.
    pub fn number_problem(&self, number: &str, numbers: &Numbers) -> Option<EntryProblem> {
        if self.cells_of(EntryField::Number, number, 0).is_err() {
            Some(EntryProblem::Unreadable(EntryField::Number))
        } else if number.starts_with("Temp-") {
            Some(EntryProblem::DraftNumber)
        } else {
            let is_used = numbers.has(number);
            is_used.then(|| EntryProblem::Used(number.to_owned()))
        }
    }

    /// A free number for a draft that was signed.
    pub fn signed_number(&self, draft: &str, numbers: &Numbers) -> Option<String> {
        let row = self.row_with(draft)?;
        let mut own = EntryDraft::default();
        for field in [EntryField::Supplier, EntryField::Description] {
            own.set(field, row.get(field));
        }
        self.fill_numbers(std::slice::from_mut(&mut own), numbers, &[]);
        own.get(EntryField::Number).map(str::to_owned)
    }
}
