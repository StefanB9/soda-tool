use std::collections::BTreeSet;

use anyhow::{Context, Result, anyhow};
use proptest::prelude::*;
use rust_decimal::Decimal;

use super::{HEAD, ROWS, book, conditions, draft, figures};
use crate::{
    check::EXCEL_TO_1970,
    entry::{EntryCell, EntryDraft, EntryField, Pasted, entry_file, read_entry_book},
    layout::{Value, test_support::Cells},
};

const DAY: u32 = 20_800;
/// The row of WKZ-9050, and the one where Acme's new row is inserted here.
const OLD: u32 = 5;
const NEW: u32 = 8;

fn value(cell: &EntryCell) -> Value {
    match cell {
        EntryCell::Empty => Value::Empty,
        EntryCell::Number(number) | EntryCell::Share(number) => Value::Number(*number),
        EntryCell::Text(text) | EntryCell::Link { text, .. } => Value::Text(text.clone()),
        EntryCell::Day(day) => Value::Number((day + EXCEL_TO_1970).into()),
    }
}

/// Pastes a line with "Skip blanks".
fn paste(sheet: &mut Cells, row: u32, first: u32, line: &[EntryCell]) {
    for (column, cell) in (first..).zip(line) {
        if *cell != EntryCell::Empty {
            sheet.0.entry((row, column)).or_default().value = value(cell);
        }
    }
}

/// The workbook after the file of a draft was pasted, before `change`.
fn after(
    draft: &EntryDraft,
    row: u32,
    change: impl Fn(&mut Cells, &mut Cells, &[EntryCell]),
) -> Result<Pasted> {
    let before = book()?;
    let own = std::slice::from_ref(draft);
    let file = entry_file(&before, own, &[], &[], &BTreeSet::new(), DAY, None);
    let file = file.map_err(|(_, problems)| anyhow!("{problems:?}"))?;
    let line = file.rows.get(1).context("no row")?;
    let (mut sheet, mut lines) = (conditions(&ROWS), figures());
    paste(&mut sheet, row, 1, line);
    if let Some(line) = file.figures.get(1) {
        paste(&mut lines, 9, 1, line);
    }
    change(&mut sheet, &mut lines, line);
    let written = before.written_cells(draft, DAY, None);
    assert_ne!(written, []);
    Ok(read_entry_book(&sheet, &lines)?.pasted(draft, &written))
}

fn column(header: &str) -> Result<u32> {
    let at = HEAD.iter().position(|head| *head == header);
    Ok(u32::try_from(at.context("no such column")?)? + 1)
}

fn shown(pasted: &Pasted) -> Vec<String> {
    let Pasted::Differs(cells) = pasted else {
        return vec![format!("{pasted:?}")];
    };
    let line = |own: &super::super::PastedCell| {
        let row = own.row.unwrap_or_default();
        format!("{row} {}: {} > {}", own.header, own.expected, own.found)
    };
    cells.iter().map(line).collect()
}

/// A draft that needs a new line of the manual figures.
fn with_line() -> Result<EntryDraft> {
    let mut own = draft()?;
    own.set(EntryField::Identifier, "Wet");
    Ok(own)
}

#[test]
fn test_pasted_finds_nothing_in_a_row_as_it_was_written() -> Result<()> {
    for own in [draft()?, with_line()?] {
        assert_eq!(after(&own, NEW, |_, _, _| {})?, Pasted::Same);
    }
    let book = book()?;
    let own = draft()?;
    let written = book.written_cells(&own, DAY, None);
    assert_eq!(book.pasted(&own, &written), Pasted::Missing);
    Ok(())
}

#[test]
fn test_pasted_names_every_cell_that_differs() -> Result<()> {
    let (share, until) = (column("Discount level 1")?, column("PoP until")?);
    let found = after(&draft()?, NEW, |sheet, _, _| {
        let mut set = |column, value| {
            sheet.0.entry((NEW, column)).or_default().value = value;
        };
        set(share, Value::Number(Decimal::new(3, 1)));
        set(until, Value::Empty);
    })?;
    let expected = ["8 PoP until: 31.12.2026 > ", "8 Discount level 1: 3% > 30%"];
    assert_eq!(shown(&found), expected);
    Ok(())
}

#[test]
fn test_pasted_sees_a_row_that_moved_by_one_column() -> Result<()> {
    let id = column("Condition ID")?;
    let found = after(&draft()?, NEW, |sheet, _, line| {
        for column in 1..=u32::try_from(HEAD.len()).unwrap_or_default() {
            sheet.0.remove(&(NEW, column));
        }
        // All but the first two columns are one to the right.
        paste(sheet, NEW, 1, line.get(..2).unwrap_or_default());
        paste(sheet, NEW, id + 2, line.get(2..).unwrap_or_default());
        sheet.0.entry((NEW, id + 1)).or_default().value = Value::Text("Acme".to_owned());
    })?;
    assert!(shown(&found).len() > 10, "{found:?}");
    Ok(())
}

#[test]
fn test_pasted_ignores_how_excel_keeps_a_value() -> Result<()> {
    let (share, sap) = (column("Discount level 1")?, column("SAP No.")?);
    let found = after(&draft()?, NEW, |sheet, _, _| {
        let mut set = |column, value| {
            sheet.0.entry((NEW, column)).or_default().value = value;
        };
        set(
            share,
            Value::Number(Decimal::new(30_000_000_000_000_004, 18)),
        );
        set(sap, Value::Text(" 77 ".to_owned()));
    })?;
    assert_eq!(found, Pasted::Same);
    Ok(())
}

#[test]
fn test_pasted_compares_the_new_line_of_the_figures() -> Result<()> {
    let own = with_line()?;
    let missing = after(&own, NEW, |_, lines, _| {
        lines.0.retain(|(row, _), _| *row != 9);
    })?;
    assert_eq!(shown(&missing), ["0 Description: Wet > "]);
    let other = after(&own, NEW, |_, lines, _| {
        let mut set = |column, value| {
            lines.0.entry((9, column)).or_default().value = value;
        };
        // The currency; figures and the month are the user's.
        set(13, Value::Text("GBP".to_owned()));
        set(8, Value::Number(5.into()));
        set(16, Value::Number(46_000.into()));
    })?;
    assert_eq!(shown(&other), ["9 currency: EUR > GBP"]);
    Ok(())
}

#[test]
fn test_pasted_tells_an_untouched_row_from_a_wrong_one() -> Result<()> {
    let mut own = draft()?;
    own.set(EntryField::Number, "WKZ-9050");
    own.set(EntryField::Replaces, "WKZ-9050");
    own.set(EntryField::Description, "Marketing Rabatt");
    let book = book()?;
    let written = book.written_cells(&own, DAY, None);
    assert_eq!(book.pasted(&own, &written), Pasted::Missing, "not pasted");
    assert_eq!(after(&own, OLD, |_, _, _| {})?, Pasted::Same);
    let share = column("Discount level 1")?;
    let found = after(&own, OLD, |sheet, _, _| {
        // As it was before.
        let old = Value::Number(Decimal::new(2, 2));
        sheet.0.entry((OLD, share)).or_default().value = old;
    })?;
    assert_eq!(shown(&found), ["5 Discount level 1: 3% > 2%"]);
    Ok(())
}

#[test]
fn test_written_cells_need_a_complete_draft() -> Result<()> {
    let own = EntryDraft::default();
    assert_eq!(book()?.written_cells(&own, DAY, None), []);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// Any single cell that gets another text is found, and only that.
    #[test]
    fn test_pasted_finds_any_changed_cell(at in 0_usize..HEAD.len()) {
        let run = || -> Result<Option<(usize, bool)>> {
            let own = draft()?;
            let header = HEAD.get(at).context("a column")?;
            let written = book()?.written_cells(&own, DAY, None);
            let is_written = written.iter().any(|cell| cell.header == *header);
            if !is_written || *header == "Condition ID" {
                return Ok(None);
            }
            let column = column(header)?;
            let found = after(&own, NEW, |sheet, _, _| {
                let other = Value::Text("something else".to_owned());
                sheet.0.entry((NEW, column)).or_default().value = other;
            })?;
            let Pasted::Differs(cells) = found else {
                return Ok(Some((0, false)));
            };
            Ok(Some((cells.len(), cells.iter().all(|cell| cell.header == *header))))
        };
        let found = run();
        prop_assert!(matches!(found, Ok(None | Some((1, true)))), "{:?}", found);
    }
}
