//! Conditions that change between price reduction and service.

use std::collections::BTreeSet;

use anyhow::{Context, Result};

use super::{
    HEAD, ROWS, conditions, contract, draft, share,
    sign::{DAY, becomes, cells, keeps, read, set, shown},
    term,
};
use crate::{
    contract::Aspect,
    entry::{EntryBook, EntryDraft, EntryField, entry_file},
    layout::{Value, test_support::Cells},
    output::OutputKind,
};

/// Adds the column for comments with a text in one row.
fn commented(mut cells: Cells, row: u32, comment: &str) -> Result<Cells> {
    let column = u32::try_from(HEAD.len())? + 1;
    for (row, text) in [(3, "Comment"), (row, comment)] {
        cells.0.entry((row, column)).or_default().value = Value::Text(text.to_owned());
    }
    Ok(cells)
}

fn invoiced(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(ToString::to_string).collect()
}

/// What changes in row 5, a service, if the contract has a price reduction.
fn reduced(book: &EntryBook, invoiced: Option<&BTreeSet<String>>) -> Vec<String> {
    let mut term = term("Marketing Rabatt", None, share(2));
    term.kind = Some(OutputKind::PriceReduction);
    shown(&book.changes(5, &contract(), &term, &[Aspect::Kind], invoiced))
}

const REDUCED: &str = "5 Considered as…: Service > Purchase Price Reduction";

#[test]
fn test_changed_kind_is_noted_if_it_was_invoiced() -> Result<()> {
    let book = read(&commented(conditions(&ROWS), 5, "")?)?;
    let own = invoiced(&["WKZ-9050"]);
    let noted = [REDUCED, "5 Comment:  > Cancel Service"];
    assert_eq!(reduced(&book, Some(&own)), noted);
    assert_eq!(reduced(&book, Some(&invoiced(&["WKZ-9051"]))), [REDUCED]);
    assert_eq!(reduced(&book, None), [REDUCED], "nobody knows");
    let book = read(&commented(conditions(&ROWS), 5, "see mail")?)?;
    let noted = [REDUCED, "5 Comment: see mail > see mail, Cancel Service"];
    assert_eq!(reduced(&book, Some(&own)), noted);
    let book = read(&commented(conditions(&ROWS), 5, "Cancel Service")?)?;
    assert_eq!(reduced(&book, Some(&own)), [REDUCED], "it says so already");
    // Older workbooks have no such column.
    let book = read(&conditions(&ROWS))?;
    assert_eq!(reduced(&book, Some(&own)), [REDUCED]);
    Ok(())
}

#[test]
fn test_other_changes_need_no_note() -> Result<()> {
    let book = read(&commented(conditions(&ROWS), 5, "")?)?;
    let term = term("Marketing Rabatt", None, share(3));
    let own = invoiced(&["WKZ-9050"]);
    let changes = book.changes(5, &contract(), &term, &[Aspect::Discount], Some(&own));
    assert_eq!(shown(&changes), ["5 Discount level 1: 2% > 3%"]);
    Ok(())
}

#[test]
fn test_signed_draft_of_another_kind_is_noted() -> Result<()> {
    let mut cells = cells()?;
    set(&mut cells, 8, "Considered as…", "Purchase Price Reduction")?;
    let book = read(&commented(cells, 8, "")?)?;
    let own = invoiced(&["WKZ-9050"]);
    let note = "8 Comment:  > Cancel Service".to_owned();
    let has_note =
        |signed, term, invoiced| shown(&book.sign(signed, term, DAY, invoiced)).contains(&note);
    let signed = keeps("WKZ-9050");
    assert!(book.signs_other_kind(&signed, None));
    assert!(has_note(&signed, None, Some(&own)));
    assert!(!has_note(&signed, None, None));
    // The signed contract says that it stays a service.
    let (contract, service) = (contract(), term("Shelf", None, share(1)));
    let terms = Some((&contract, &service));
    assert!(!book.signs_other_kind(&signed, terms));
    assert!(!has_note(&signed, terms, Some(&own)));
    // A new number has no invoices.
    let signed = becomes("WKZ-9054", Some("WKZ-9050"));
    assert!(!book.signs_other_kind(&signed, None));
    assert!(!has_note(&signed, None, Some(&own)));
    Ok(())
}

#[test]
fn test_file_notes_a_changed_kind() -> Result<()> {
    let book = read(&commented(conditions(&ROWS), 5, "")?)?;
    let mut own = draft()?;
    own.set(EntryField::Description, "Marketing Rabatt");
    own.set(EntryField::Kind, "Purchase Price Reduction");
    own.set(EntryField::Number, "WKZ-9050");
    own.set(EntryField::Replaces, "WKZ-9050");
    let none = BTreeSet::new();
    let written = |own: &EntryDraft, invoiced| -> Result<String> {
        let drafts = std::slice::from_ref(own);
        let file = entry_file(&book, drafts, &[], &[], &none, DAY, invoiced);
        let file = file.map_err(|(_, problems)| anyhow::anyhow!("{problems:?}"))?;
        let line = file.rows.get(1).context("no line")?;
        Ok(line.last().context("no cell")?.to_string())
    };
    let comment = |invoiced| written(&own, invoiced);
    let ids = invoiced(&["WKZ-9050"]);
    assert_eq!(comment(Some(&ids))?, "Cancel Service");
    // The number of an agreement stays next to it.
    let mut both = own.clone();
    both.set(EntryField::Comment, "3B");
    assert_eq!(written(&both, Some(&ids))?, "3B, Cancel Service");
    assert_eq!(written(&both, Some(&none))?, "3B");
    assert!(book.changes_kind("WKZ-9050", "Purchase Price Reduction"));
    assert!(!book.changes_kind("WKZ-9050", "Service"));
    assert!(!book.changes_kind("Temp-0003", "Purchase Price Reduction"));
    assert_eq!(comment(Some(&none))?, "");
    // The step says why.
    let mut term = term("Marketing Rabatt", None, share(2));
    term.kind = Some(OutputKind::PriceReduction);
    let changes = book.changes(
        5,
        &contract(),
        &term,
        &[Aspect::Kind],
        Some(&invoiced(&["WKZ-9050"])),
    );
    let file = entry_file(&book, &[], &changes, &[], &none, DAY, None);
    let file = file.map_err(|(_, problems)| anyhow::anyhow!("{problems:?}"))?;
    let why = file.changes.last().and_then(|step| step.last());
    let why = why.context("no step")?.to_string();
    assert_eq!(why, "It was already invoiced as the other kind");
    Ok(())
}
