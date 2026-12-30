//! The file with the new rows.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    CellChange, EntryBook, EntryCell, EntryDraft, EntryField, EntryProblem, EntryRow, SignedDraft,
    Signing, check::column_name, kind::why_noted, replace::why_status,
};
use crate::{check::CONDITIONS, layout::Value};

/// The sheet with the manual figures.
const FIGURES: &str = "Manual Entries";

/// The rows of a file's sheets, each with its header first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntryFile {
    /// The new conditions, in the columns of the conditions sheet.
    pub rows: Vec<Vec<EntryCell>>,
    /// The new lines of the manual figures, in that sheet's columns.
    pub figures: Vec<Vec<EntryCell>>,
    /// What to do by hand, in this order.
    pub changes: Vec<Vec<EntryCell>>,
}

/// A text, or an empty cell.
fn text(text: impl Into<String>) -> EntryCell {
    let text = text.into();
    if text.is_empty() {
        EntryCell::Empty
    } else {
        EntryCell::Text(text)
    }
}

/// A row of cells from some of its columns.
fn wide(width: usize, cells: BTreeMap<u32, EntryCell>) -> Vec<EntryCell> {
    let mut row = vec![EntryCell::Empty; width];
    for (column, cell) in cells {
        let index = usize::try_from(column)
            .ok()
            .and_then(|column| column.checked_sub(1));
        if let Some(own) = index.and_then(|index| row.get_mut(index)) {
            *own = cell;
        }
    }
    row
}

fn change_line(book: &EntryBook, change: &CellChange, why: &str) -> Vec<EntryCell> {
    vec![
        text("Change the cell"),
        text(CONDITIONS),
        EntryCell::Number(change.row.into()),
        text(column_name(change.column)),
        text(&change.header),
        text(&change.id),
        change.old.clone(),
        book.linked(change.column, change.new.clone()),
        text(why),
    ]
}

/// A step that is not about one cell.
fn step(what: String, sheet: &str, row: u32, why: &str) -> Vec<EntryCell> {
    let empty = EntryCell::Empty;
    vec![
        text(what),
        text(sheet),
        EntryCell::Number(row.into()),
        empty.clone(),
        empty.clone(),
        empty.clone(),
        empty.clone(),
        empty,
        text(why),
    ]
}

/// "1 copy" or "2 copies".
fn copies(count: u32) -> String {
    if count == 1 {
        "1 copy".to_owned()
    } else {
        format!("{count} copies")
    }
}

/// "line 2" or "lines 2 to 4".
fn line_range(first: u32, count: u32) -> String {
    if count == 1 {
        format!("line {first}")
    } else {
        format!("lines {first} to {}", first + count - 1)
    }
}

/// What a cancelled row says.
pub(super) const CANCELLED: &str = "Cancel, Old";

const PASTE: &str = "Paste Special with Values and Skip blanks";

/// The links to the tickets are formulas, which "Values" would turn into
/// texts. Everything else in these rows is a value either way.
const PASTE_ROWS: &str = "Paste Special with Formulas and Skip blanks";

/// Why a listed cell changes.
fn why(change: &CellChange, changes: &[CellChange], signed: &[SignedDraft]) -> String {
    let own = |one: &SignedDraft| {
        let draft = &one.draft;
        match &one.signing {
            Signing::Keeps(number) | Signing::Becomes { number, .. } if *draft == change.id => {
                Some(format!("The draft is signed as {number}"))
            }
            Signing::Becomes { number, replaces } if replaces.as_ref() == Some(&change.id) => {
                Some(format!("Replaced by {number}"))
            }
            _ => None,
        }
    };
    let is_cancelled = || {
        let mut own = changes.iter().filter(|one| one.id == change.id);
        own.any(|one| one.new == text(CANCELLED))
    };
    signed.iter().find_map(own).unwrap_or_else(|| {
        let why = if is_cancelled() {
            "It is cancelled"
        } else {
            let known = why_status(&change.new).or_else(|| why_noted(&change.new));
            known.unwrap_or("The contract says so")
        };
        why.to_owned()
    })
}

/// The rows of cancelled drafts, those that signed drafts replace and those
/// that a new contract does not have, from the bottom up, and those of them
/// that can be deleted.
fn deletions(
    book: &EntryBook,
    signed: &[SignedDraft],
    dropped: &BTreeSet<String>,
) -> (Vec<Vec<EntryCell>>, BTreeSet<u32>) {
    let mut own = BTreeMap::new();
    for row in dropped.iter().filter_map(|id| book.row_with(id)) {
        let why = "The new contract does not have it";
        own.insert(row.row, (row.id(), why.to_owned()));
    }
    for one in signed {
        let why = match &one.signing {
            Signing::Keeps(_) => format!("The row of {} has its number now", one.draft),
            _ => "The contract was cancelled".to_owned(),
        };
        if let Some(row) = book.deleted_by(one) {
            own.insert(row.row, (row.id(), why));
        }
    }
    let mut deleted = BTreeSet::new();
    let mut steps = Vec::with_capacity(own.len());
    for (row, (id, why)) in own.into_iter().rev() {
        let what = if let Some(cells) = book.uses.get(&row) {
            let cells = cells.join(", ");
            format!("Change the formulas in {cells}, then delete the row")
        } else {
            deleted.insert(row);
            "Delete the row".to_owned()
        };
        let why = format!("{why}. If #REF! appears anywhere, undo it");
        let mut step = step(what, CONDITIONS, row, &why);
        if let Some(cell) = step.get_mut(5) {
            *cell = text(id);
        }
        steps.push(step);
    }
    (steps, deleted)
}

/// The steps that give a row the new terms in a line of the file: pasting it
/// and emptying what pasting leaves.
fn overwrite(
    book: &EntryBook,
    row: &EntryRow,
    emptied: &[CellChange],
    line: u32,
) -> Vec<Vec<EntryCell>> {
    let what = format!(
        "Paste line {line} of \"New rows\" over row {}: {PASTE_ROWS}",
        row.row
    );
    let why = "The condition keeps its number and gets the new terms";
    let mut paste = step(what, CONDITIONS, row.row, why);
    if let Some(cell) = paste.get_mut(5) {
        *cell = text(row.id());
    }
    let emptied = emptied
        .iter()
        .map(|change| change_line(book, change, "The new terms leave it empty"));
    std::iter::once(paste).chain(emptied).collect()
}

/// The steps for new lines of the manual figures.
fn figure_steps(book: &EntryBook, count: usize) -> Vec<Vec<EntryCell>> {
    let mut steps = Vec::new();
    if let Ok(count @ 1..) = u32::try_from(count) {
        let last = book.figures.last_row;
        let what = format!(
            "Insert {} of row {last} below it, empty what is typed there, then paste {} of \
             \"Manual entries\": {PASTE}",
            copies(count),
            line_range(2, count),
        );
        steps.push(step(
            what,
            FIGURES,
            last,
            "The new conditions use these figures",
        ));
        let header = format!("PV {}", book.year - 1);
        let column = column_name(book.figures.columns.last_year);
        let what = format!("Fill in \"{header}\" in column {column} of the new lines");
        steps.push(step(
            what,
            FIGURES,
            last + 1,
            "The app does not know last year's purchases",
        ));
    }
    steps
}

/// Builds the file for some drafts, changes, signed drafts and rows to delete
/// on a day. A draft that cannot be written is named by its position.
/// `invoiced` are the conditions with postings of the workbook's year, if that
/// is known.
pub fn entry_file(
    book: &EntryBook,
    drafts: &[EntryDraft],
    changes: &[CellChange],
    signed: &[SignedDraft],
    dropped: &BTreeSet<String>,
    day: u32,
    invoiced: Option<&BTreeSet<String>>,
) -> Result<EntryFile, (usize, Vec<EntryProblem>)> {
    let mut steps: Vec<Vec<EntryCell>> = Vec::new();
    steps.extend(
        changes
            .iter()
            .map(|change| change_line(book, change, &why(change, changes, signed))),
    );
    let mut cancelled = BTreeSet::new();
    // The drafts by where they belong; the first place is the lowest.
    let mut overwritten: Vec<(&EntryRow, BTreeMap<u32, EntryCell>, Vec<CellChange>)> = Vec::new();
    let mut places: BTreeMap<(u32, &str), Vec<BTreeMap<u32, EntryCell>>> = BTreeMap::new();
    let mut figures: Vec<Vec<EntryCell>> = vec![book.figures.headers.iter().map(text).collect()];
    let mut added = BTreeSet::new();
    for (index, draft) in drafts.iter().enumerate() {
        let cells = book
            .cells(draft, day)
            .map_err(|problems| (index, problems))?;
        let get = |field| draft.get(field).unwrap_or_default();
        let (supplier, replaced) = (get(EntryField::Supplier), get(EntryField::Replaces));
        // A row that is overwritten goes on.
        let is_ended = !replaced.is_empty() && replaced != get(EntryField::Number);
        if is_ended && cancelled.insert(replaced) {
            let why = format!("Replaced by {}", get(EntryField::Number));
            let own = book.cancel(replaced, day);
            steps.extend(own.iter().map(|change| change_line(book, change, &why)));
        }
        if let Some(row) = book.taken_over(draft) {
            let (mut cells, emptied) = book.overwrite(draft, row, cells);
            let note = book.kind_note(row, row, get(EntryField::Kind), invoiced);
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
            overwritten.push((row, cells, emptied));
        } else {
            let place = (book.place(supplier), supplier);
            places.entry(place).or_default().push(cells);
        }
        let line = get(EntryField::Identifier);
        if !line.is_empty() && !book.has_figures(supplier, line) && added.insert((supplier, line)) {
            figures.push(book.figure_line(draft));
        }
    }
    let mut rows: Vec<Vec<EntryCell>> = vec![book.headers.iter().map(text).collect()];
    for (row, cells, emptied) in overwritten {
        let line = u32::try_from(rows.len()).unwrap_or(u32::MAX - 1) + 1;
        steps.append(&mut overwrite(book, row, &emptied, line));
        rows.push(book.new_row(cells));
    }
    let (mut own, deleted) = deletions(book, signed, dropped);
    steps.append(&mut own);
    // Where a row is once those are gone.
    let moved = |row: u32| {
        let above = u32::try_from(deleted.range(..=row).count());
        row.saturating_sub(above.unwrap_or_default())
    };
    // From the bottom up, so that the rows above keep their numbers.
    // The template row is below all of them and moves down.
    let mut template = moved(book.template);
    for ((below, supplier), own) in places.into_iter().rev() {
        let below = moved(below);
        let first = u32::try_from(rows.len()).unwrap_or(u32::MAX - 1) + 1;
        let count = u32::try_from(own.len()).unwrap_or(1);
        let what = format!(
            "Insert {} of row {} below row {below}, then paste {} of \"New rows\" there: \
             {PASTE_ROWS}",
            copies(count),
            template,
            line_range(first, count),
        );
        template += count;
        steps.push(step(
            what,
            CONDITIONS,
            below,
            &format!("New conditions of {supplier}"),
        ));
        rows.extend(own.into_iter().map(|cells| book.new_row(cells)));
    }
    steps.append(&mut figure_steps(book, figures.len() - 1));
    let head = [
        "Step",
        "Sheet",
        "Row",
        "Column",
        "Header",
        "Condition",
        "Old",
        "New",
        "Why",
    ];
    let mut changes = vec![head.map(text).to_vec()];
    changes.append(&mut steps);
    Ok(EntryFile {
        rows,
        figures,
        changes,
    })
}

impl EntryBook {
    /// A new condition's line, with a link to its ticket.
    fn new_row(&self, cells: BTreeMap<u32, EntryCell>) -> Vec<EntryCell> {
        let cells = cells.into_iter();
        let cells = cells.map(|(column, cell)| (column, self.linked(column, cell)));
        wide(self.headers.len(), cells.collect())
    }

    /// The line of the manual figures that a draft needs.
    fn figure_line(&self, draft: &EntryDraft) -> Vec<EntryCell> {
        let own = &self.figures;
        let columns = &own.columns;
        let get = |field| draft.get(field).unwrap_or_default();
        let source = get(EntryField::Source);
        let sap = get(EntryField::SapNumber);
        let sap = sap.parse().map_or_else(|_| text(sap), EntryCell::Number);
        let mut cells = BTreeMap::from([
            (columns.contractor, text(get(EntryField::Contractor))),
            (columns.supplier, text(get(EntryField::Supplier))),
            (columns.description, text(get(EntryField::Identifier))),
            (columns.source, text(source)),
            (columns.sap, sap),
            (columns.share, EntryCell::Number(1.into())),
            (columns.currency, text(get(EntryField::Currency))),
        ]);
        if let Some(by) = own.reported_by.get(source) {
            cells.insert(columns.reported_by, text(by));
        }
        if let Some(Value::Number(month)) = own.month {
            cells.insert(columns.month, EntryCell::Number(month));
        }
        wide(own.headers.len(), cells)
    }
}
