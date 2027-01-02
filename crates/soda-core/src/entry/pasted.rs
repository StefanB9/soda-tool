//! Compares a row of the workbook with what was written for it.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    EntryBook, EntryCell, EntryDraft, EntryField, EntryProblem, EntryRow, change::old_cell,
};
use crate::layout::Value;

/// The sheet of a cell that was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntrySheet {
    /// The sheet with the conditions.
    Conditions,
    /// The manual figures.
    Figures,
}

/// A cell of a new condition as it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenCell {
    /// Its sheet.
    pub sheet: EntrySheet,
    /// The column's header.
    pub header: String,
    /// What belongs there.
    pub new: EntryCell,
    /// What the workbook had there; nothing for a new row.
    pub old: EntryCell,
}

/// A cell that is not as it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastedCell {
    /// Its sheet.
    pub sheet: EntrySheet,
    /// Its row; none if the whole line is missing.
    pub row: Option<u32>,
    /// The column's header.
    pub header: String,
    /// What was written.
    pub expected: EntryCell,
    /// What the workbook has.
    pub found: EntryCell,
}

/// What became of a condition that was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pasted {
    /// The workbook does not have it yet.
    Missing,
    /// Every cell is as it was written.
    Same,
    /// These cells are not.
    Differs(Vec<PastedCell>),
}

/// The cells of a draft, and where they go.
pub(super) struct DraftCells<'a> {
    /// The row that it overwrites.
    pub(super) row: Option<&'a EntryRow>,
    pub(super) cells: BTreeMap<u32, EntryCell>,
    /// The cells of that row that become empty.
    pub(super) emptied: Vec<super::CellChange>,
}

/// True if a cell holds what was written. Excel rounds numbers, and a number
/// can be written as a text.
fn is_same(found: &EntryCell, expected: &EntryCell) -> bool {
    let text = |cell: &EntryCell| {
        let cell = match cell {
            EntryCell::Number(number) => EntryCell::Number(number.round_dp(6)),
            EntryCell::Share(share) => EntryCell::Share(share.round_dp(6)),
            cell => cell.clone(),
        };
        // Excel has its own line breaks.
        let text = cell.to_string();
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    match (found, expected) {
        (EntryCell::Share(found), EntryCell::Share(expected)) => {
            found.round_dp(6) == expected.round_dp(6)
        }
        _ => text(found) == text(expected),
    }
}

impl EntryBook {
    /// The cells that a draft's row gets on a day. `invoiced` are the
    /// conditions with postings of the workbook's year, if that is known.
    pub(super) fn draft_cells(
        &self,
        draft: &EntryDraft,
        day: u32,
        invoiced: Option<&BTreeSet<String>>,
    ) -> Result<DraftCells<'_>, Vec<EntryProblem>> {
        let cells = self.cells(draft, day)?;
        let Some(row) = self.taken_over(draft) else {
            return Ok(DraftCells {
                row: None,
                cells,
                emptied: Vec::new(),
            });
        };
        let (mut cells, emptied) = self.overwrite(draft, row, cells);
        let get = |field| draft.get(field).unwrap_or_default();
        let note = self.kind_note(row, row, get(EntryField::Kind), invoiced);
        if let Some((column, note)) = note {
            // Both are comments.
            let (own, note) = (get(EntryField::Comment), note.to_string());
            let is_there = own.is_empty() || note.contains(own);
            let text = if is_there {
                note
            } else {
                format!("{own}, {note}")
            };
            cells.insert(column, EntryCell::Text(text));
        }
        Ok(DraftCells {
            row: Some(row),
            cells,
            emptied,
        })
    }

    /// The cells that are written for a draft on a day, to compare them once
    /// they are pasted. There are none for a draft that cannot be written.
    pub fn written_cells(
        &self,
        draft: &EntryDraft,
        day: u32,
        invoiced: Option<&BTreeSet<String>>,
    ) -> Vec<WrittenCell> {
        let Ok(own) = self.draft_cells(draft, day, invoiced) else {
            return Vec::new();
        };
        let emptied = own.emptied.iter();
        let emptied = emptied.map(|change| (change.column, EntryCell::Empty));
        let cells = own.cells.into_iter().chain(emptied);
        let mut written: Vec<WrittenCell> = cells
            .map(|(column, new)| WrittenCell {
                sheet: EntrySheet::Conditions,
                header: self.header(column),
                old: own
                    .row
                    .map_or(EntryCell::Empty, |row| self.old(row, column, &new)),
                new,
            })
            .collect();
        let get = |field| draft.get(field).unwrap_or_default();
        let (supplier, line) = (get(EntryField::Supplier), get(EntryField::Identifier));
        if !line.is_empty() && !self.has_figures(supplier, line) {
            // The month changes with every update.
            let month = self.figures.columns.month;
            let cells = (1..).zip(self.figure_line(draft));
            let cells =
                cells.filter(|(column, cell)| *column != month && *cell != EntryCell::Empty);
            written.extend(cells.map(|(column, new)| WrittenCell {
                sheet: EntrySheet::Figures,
                header: self.figure_header(column),
                new,
                old: EntryCell::Empty,
            }));
        }
        written
    }

    fn figure_header(&self, column: u32) -> String {
        let index = usize::try_from(column).ok();
        let index = index.and_then(|column| column.checked_sub(1));
        let header = index.and_then(|index| self.figures.headers.get(index));
        header.cloned().unwrap_or_default()
    }

    /// Compares what was written for a draft with its row and its line of the
    /// manual figures.
    pub fn pasted(&self, draft: &EntryDraft, written: &[WrittenCell]) -> Pasted {
        let number = draft.get(EntryField::Number).unwrap_or_default();
        let Some(row) = self.row_with(number) else {
            return Pasted::Missing;
        };
        let in_sheet = |sheet| written.iter().filter(move |cell| cell.sheet == sheet);
        let mut differs = Vec::new();
        let mut is_untouched = true;
        for cell in in_sheet(EntrySheet::Conditions) {
            let mut columns = row.values.keys();
            let column = columns.find(|column| self.header(**column) == cell.header);
            let found = column.map(|column| self.old(row, *column, &cell.new));
            let found = found.unwrap_or_default();
            let before = column.map(|column| self.old(row, *column, &cell.old));
            is_untouched &= is_same(&before.unwrap_or_default(), &cell.old);
            if !is_same(&found, &cell.new) {
                differs.push(PastedCell {
                    sheet: cell.sheet,
                    row: Some(row.row),
                    header: cell.header.clone(),
                    expected: cell.new.clone(),
                    found,
                });
            }
        }
        // A number that is used again was there before.
        if is_untouched && !differs.is_empty() {
            return Pasted::Missing;
        }
        let figures: Vec<&WrittenCell> = in_sheet(EntrySheet::Figures).collect();
        differs.append(&mut self.pasted_figures(draft, &figures));
        if differs.is_empty() {
            Pasted::Same
        } else {
            Pasted::Differs(differs)
        }
    }

    fn pasted_figures(&self, draft: &EntryDraft, written: &[&WrittenCell]) -> Vec<PastedCell> {
        if written.is_empty() {
            return Vec::new();
        }
        let get = |field| draft.get(field).unwrap_or_default().to_owned();
        let line = (get(EntryField::Supplier), get(EntryField::Identifier));
        let Some((row, values)) = self.figures.lines.get(&line) else {
            return vec![PastedCell {
                sheet: EntrySheet::Figures,
                row: None,
                header: self.figure_header(self.figures.columns.description),
                expected: EntryCell::Text(line.1),
                found: EntryCell::Empty,
            }];
        };
        let mut differs = Vec::new();
        for cell in written {
            let value = |values: &BTreeMap<u32, Value>| {
                let mut own = values.iter();
                let own = own.find(|(column, _)| self.figure_header(**column) == cell.header);
                old_cell(own.map(|(_, value)| value), &cell.new)
            };
            let found = value(values);
            if !is_same(&found, &cell.new) {
                differs.push(PastedCell {
                    sheet: EntrySheet::Figures,
                    row: Some(*row),
                    header: cell.header.clone(),
                    expected: cell.new.clone(),
                    found,
                });
            }
        }
        differs
    }
}
