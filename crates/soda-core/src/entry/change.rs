//! The cells of existing rows that change.

use std::collections::BTreeSet;

use rust_decimal::Decimal;

use super::{EntryBook, EntryCell, EntryField, EntryRow, prefill::term_values, sheets::CANCELLED};
use crate::{
    check::EXCEL_TO_1970,
    contract::{Aspect, Contract, ContractTerm},
    layout::Value,
};

/// A cell that the user changes by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellChange {
    /// The condition's number.
    pub id: String,
    /// Its row in the conditions sheet.
    pub row: u32,
    /// The column, counted from 1.
    pub column: u32,
    /// The column's header.
    pub header: String,
    /// What stands there.
    pub old: EntryCell,
    /// What belongs there.
    pub new: EntryCell,
}

/// A change as it is remembered: rows and columns can move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedChange {
    /// The condition's number.
    pub id: String,
    /// The column's header.
    pub header: String,
    /// What belongs there.
    pub new: EntryCell,
}

impl From<&CellChange> for PlannedChange {
    fn from(change: &CellChange) -> Self {
        Self {
            id: change.id.clone(),
            header: change.header.clone(),
            new: change.new.clone(),
        }
    }
}

/// What a cell holds, as a cell like `new`.
pub(super) fn old_cell(value: Option<&Value>, new: &EntryCell) -> EntryCell {
    match value {
        None | Some(Value::Empty) => EntryCell::Empty,
        Some(Value::Number(number)) => {
            let day = matches!(new, EntryCell::Day(_)).then(|| {
                let serial = u32::try_from(number.trunc()).ok()?;
                serial.checked_sub(EXCEL_TO_1970)
            });
            // Excel's fractions are not exact.
            let number: Decimal = number.round_dp(6).normalize();
            // A larger number is an amount.
            let is_share = matches!(new, EntryCell::Share(_)) && number.abs() <= Decimal::TEN;
            match day.flatten() {
                Some(day) => EntryCell::Day(day),
                None if is_share => EntryCell::Share(number),
                None => EntryCell::Number(number),
            }
        }
        Some(Value::Text(text) | Value::Error(text)) => match text.trim() {
            "" => EntryCell::Empty,
            text => EntryCell::Text(text.to_owned()),
        },
        Some(Value::Other) => EntryCell::Text("TRUE/FALSE".to_owned()),
    }
}

impl EntryBook {
    /// A cell that shows what kind of value a row has in a column.
    pub(super) fn kind(&self, row: &EntryRow, column: u32) -> EntryCell {
        let columns = &self.columns;
        let days = [EntryField::From, EntryField::Until, EntryField::Due];
        let mut days = days.into_iter().filter_map(|day| columns.plain.get(&day));
        let is_share = |unit| old_cell(row.values.get(&unit), &EntryCell::Empty).is("in %");
        let mut levels = columns.levels.iter();
        if column == columns.excluded || days.any(|day| *day == column) {
            EntryCell::Day(0)
        } else if levels.any(|(from, discount)| {
            (*from == column && is_share(columns.levels_in))
                || (*discount == column && is_share(columns.discount_in))
        }) {
            EntryCell::Share(Decimal::ZERO)
        } else {
            EntryCell::Empty
        }
    }

    /// What a row holds, as a cell like the one that takes its place.
    pub(super) fn old(&self, row: &EntryRow, column: u32, new: &EntryCell) -> EntryCell {
        let value = row.values.get(&column);
        if *new == EntryCell::Empty {
            old_cell(value, &self.kind(row, column))
        } else {
            old_cell(value, new)
        }
    }

    /// The cells of a row that a contract changes, for some of the aspects
    /// that differ. `invoiced` are the conditions with postings of the
    /// workbook's year, if that is known.
    pub fn changes(
        &self,
        row: u32,
        contract: &Contract,
        term: &ContractTerm,
        aspects: &[Aspect],
        invoiced: Option<&BTreeSet<String>>,
    ) -> Vec<CellChange> {
        let Some(row) = self.rows.iter().find(|own| own.row == row) else {
            return Vec::new();
        };
        let mut values = term_values(contract, term);
        // A signed contract makes the row count again.
        values.push((EntryField::Signed, "yes".to_owned()));
        let mut changes = Vec::new();
        for aspect in aspects {
            let field = match aspect {
                Aspect::Discount | Aspect::Levels => EntryField::Grants,
                Aspect::Interpolation => EntryField::Interpolated,
                Aspect::Currency => EntryField::Currency,
                Aspect::Invoicing => EntryField::Invoicing,
                Aspect::Due => EntryField::Due,
                Aspect::Kind => EntryField::Kind,
                Aspect::Extension => EntryField::Validity,
                Aspect::Counts => EntryField::Signed,
            };
            let value = values.iter().find(|(own, _)| *own == field);
            let cells = value.and_then(|(_, text)| self.cells_of(field, text, 0).ok());
            changes.extend(self.changed(row, cells.unwrap_or_default()));
            if let (Aspect::Kind, Some((_, kind))) = (aspect, value) {
                let note = self.kind_note(row, row, kind, invoiced);
                changes.extend(self.changed(row, note.into_iter().collect()));
            }
        }
        changes
    }

    /// Where a planned change belongs in this workbook; `None` if it has no
    /// such condition or column. The old value is the new one if it is done.
    pub fn resolve(&self, plan: &PlannedChange) -> Option<CellChange> {
        let row = self.row_with(&plan.id)?;
        let mut columns = row.values.iter();
        let (column, _) = columns.find(|(column, _)| self.header(**column) == plan.header)?;
        Some(CellChange {
            id: plan.id.clone(),
            row: row.row,
            column: *column,
            header: plan.header.clone(),
            old: self.old(row, *column, &plan.new),
            new: plan.new.clone(),
        })
    }

    /// The cells that cancel a condition on a day.
    pub fn cancel(&self, id: &str, day: u32) -> Vec<CellChange> {
        let Some(row) = self.row_with(id) else {
            return Vec::new();
        };
        let text = |text: &str| EntryCell::Text(text.to_owned());
        let cells = vec![
            (self.columns.agreement, text("old")),
            (self.columns.excluded, EntryCell::Day(day)),
            (self.columns.comment, text(CANCELLED)),
        ];
        self.changed(row, cells)
    }

    pub(super) fn changed(&self, row: &EntryRow, cells: Vec<(u32, EntryCell)>) -> Vec<CellChange> {
        cells
            .into_iter()
            .map(|(column, new)| CellChange {
                id: row.get(EntryField::Number).to_owned(),
                row: row.row,
                column,
                header: self.header(column),
                old: self.old(row, column, &new),
                new,
            })
            .filter(|change| change.old != change.new)
            .collect()
    }

    pub(super) fn header(&self, column: u32) -> String {
        let index = usize::try_from(column)
            .ok()
            .and_then(|column| column.checked_sub(1));
        let header = index.and_then(|index| self.headers.get(index));
        header.cloned().unwrap_or_default()
    }
}
