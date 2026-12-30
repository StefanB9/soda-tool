use std::collections::BTreeSet;

use anyhow::{Context, Result};
use rust_decimal::Decimal;

use super::{HEAD, ROWS, conditions, figures};
use crate::{
    entry::{
        CellChange, EntryBook, EntryCell, EntryHint, EntryProblem, Numbers, SignedDraft, Signing,
        entry_file, read_entry_book,
    },
    layout::{Formula, Value, test_support::Cells},
};

pub(super) const DAY: u32 = 20_800;

pub(super) fn set(cells: &mut Cells, row: u32, header: &str, value: &str) -> Result<()> {
    let column = HEAD.iter().position(|head| *head == header);
    let column = u32::try_from(column.with_context(|| format!("no {header}"))?)? + 1;
    let own = cells.0.entry((row, column)).or_default();
    own.value = match value.parse::<Decimal>() {
        Ok(number) => Value::Number(number),
        Err(_) if value.is_empty() => Value::Empty,
        Err(_) => Value::Text(value.to_owned()),
    };
    Ok(())
}

/// Row 8, "Shelf", is a draft.
pub(super) fn cells() -> Result<Cells> {
    let mut cells = conditions(&ROWS);
    for (header, value) in [
        ("JV SIGNED", "no"),
        ("agreed / draft", "draft"),
        ("status of agreement (categorisation)", "probable"),
        ("Condition to be not considered", "45700"),
        ("Comment consideration", "Not Signed Yet"),
    ] {
        set(&mut cells, 8, header, value)?;
    }
    Ok(cells)
}

pub(super) fn read(cells: &Cells) -> Result<EntryBook> {
    Ok(read_entry_book(cells, &figures())?)
}

/// A book whose draft is named like the signed row 5.
pub(super) fn renewed() -> Result<EntryBook> {
    let mut cells = cells()?;
    set(&mut cells, 8, "Description (on JV)", " marketing  RABATT")?;
    read(&cells)
}

pub(super) fn keeps(id: &str) -> SignedDraft {
    SignedDraft {
        draft: "Temp-0003".to_owned(),
        signing: Signing::Keeps(id.to_owned()),
    }
}

pub(super) fn becomes(number: &str, replaces: Option<&str>) -> SignedDraft {
    SignedDraft {
        draft: "Temp-0003".to_owned(),
        signing: Signing::Becomes {
            number: number.to_owned(),
            replaces: replaces.map(str::to_owned),
        },
    }
}

pub(super) fn shown(changes: &[CellChange]) -> Vec<String> {
    let line = |change: &CellChange| {
        let CellChange {
            row,
            header,
            old,
            new,
            ..
        } = change;
        format!("{row} {header}: {old} > {new}")
    };
    changes.iter().map(line).collect()
}

pub(super) const COUNTS: [&str; 5] = [
    "8 JV SIGNED: no > yes",
    "8 agreed / draft: draft > agreed",
    "8 status of agreement (categorisation): probable > certain",
    "8 Condition to be not considered: 12.02.2025 > ",
    "8 Comment consideration: Not Signed Yet > ",
];

#[test]
fn test_drafts_are_unsigned_rows_and_counting_ones_with_a_draft_number() -> Result<()> {
    let ids = |book: &EntryBook| -> Vec<String> {
        book.drafts().map(|row| row.id().to_owned()).collect()
    };
    let mut cells = cells()?;
    assert_eq!(ids(&read(&cells)?), ["Temp-0003"]);
    // Signed, but the number was forgotten.
    let signed = conditions(&ROWS);
    assert_eq!(ids(&read(&signed)?), ["Temp-0003"]);
    set(&mut cells, 8, "JV SIGNED", "yes")?;
    assert_eq!(ids(&read(&cells)?), Vec::<String>::new(), "a calculation");
    set(&mut cells, 5, "JV SIGNED", "no")?;
    assert_eq!(ids(&read(&cells)?), ["WKZ-9050"]);
    Ok(())
}

#[test]
fn test_same_named_ignores_only_capitals_and_spaces() -> Result<()> {
    let same = |name: &str| -> Result<usize> {
        let mut cells = cells()?;
        set(&mut cells, 8, "Description (on JV)", name)?;
        Ok(read(&cells)?.same_named("Temp-0003").len())
    };
    assert_eq!(same("Marketing  rabatt ")?, 1);
    assert_eq!(same("Marketing Discount")?, 0, "only the same meaning");
    let mut similar = cells()?;
    set(&mut similar, 8, "Description (on JV)", "Marketing Discount")?;
    let similar = read(&similar)?;
    let similar = similar.similar_named("Temp-0003");
    assert_eq!(similar.first().map(|row| row.id()), Some("WKZ-9050"));
    assert_eq!(
        renewed()?.similar_named("Temp-0003").len(),
        0,
        "it is the same"
    );
    assert_eq!(same("Newsletter")?, 0);
    let mut cells = cells()?;
    set(&mut cells, 8, "Description (on JV)", "Data")?;
    let book = read(&cells)?;
    let same: Vec<&str> = book
        .same_named("Temp-0003")
        .iter()
        .map(|row| row.id())
        .collect();
    assert_eq!(same, ["WKZ-9051"], "not the one of Bolt");
    set(&mut cells, 6, "status of agreement (categorisation)", "old")?;
    assert_eq!(read(&cells)?.same_named("Temp-0003").len(), 0, "cancelled");
    Ok(())
}

#[test]
fn test_sign_gives_the_draft_a_number() -> Result<()> {
    let book = read(&cells()?)?;
    let changes = book.sign(&becomes("WKZ-9054", None), None, DAY, None);
    let mut expected = vec!["8 Condition ID: Temp-0003 > WKZ-9054"];
    expected.extend(COUNTS);
    assert_eq!(shown(&changes), expected);
    let changes = book.sign(&becomes("WKZ-9054", Some("WKZ-9051")), None, DAY, None);
    let cancelled = [
        "6 status of agreement (categorisation): certain > old",
        "6 Condition to be not considered:  > 13.12.2026",
        "6 Comment consideration:  > Cancel, Old",
    ];
    assert_eq!(shown(&changes)[6..], cancelled);
    assert_eq!(book.sign(&keeps("other"), None, DAY, None), []);
    Ok(())
}

#[test]
fn test_signing_number_is_free_and_none_of_a_draft() -> Result<()> {
    let book = read(&cells()?)?;
    let numbers = Numbers::new(["WKZ-9050"]);
    assert_eq!(book.number_problem("WKZ-9054", &numbers), None);
    for (number, problem) in [
        ("WKZ-9050", EntryProblem::Used("WKZ-9050".to_owned())),
        ("Temp-0009", EntryProblem::DraftNumber),
        ("9054", EntryProblem::Unreadable(super::EntryField::Number)),
    ] {
        assert_eq!(book.number_problem(number, &numbers), Some(problem));
    }
    Ok(())
}

#[test]
fn test_grants_of_a_row_in_words() -> Result<()> {
    let mut cells = cells()?;
    let of = |cells: &Cells| -> Result<Option<String>> {
        Ok(read(cells)?
            .grants("WKZ-9050")
            .map(|offer| offer.to_string()))
    };
    assert_eq!(of(&cells)?.as_deref(), Some("2%"));
    set(&mut cells, 5, "Growth level 2", "500")?;
    set(&mut cells, 5, "Discount level 2", "0.05")?;
    assert_eq!(
        of(&cells)?.as_deref(),
        Some("from 0.00: 2%, from 500.00: 5%")
    );
    set(&mut cells, 5, "Discount in € / %", "in €")?;
    set(&mut cells, 5, "Discount level 1", "0")?;
    set(&mut cells, 5, "Discount level 2", "75")?;
    assert_eq!(
        of(&cells)?.as_deref(),
        Some("from 0.00: 0.00, from 500.00: 75.00")
    );
    Ok(())
}

#[test]
fn test_cancelled_draft_only_loses_its_row() -> Result<()> {
    let mut cells = cells()?;
    cells.0.entry((4, 38)).or_default().formula = Some(Formula::Own("AD8*2".to_owned()));
    let cancelled = SignedDraft {
        draft: "Temp-0003".to_owned(),
        signing: Signing::Cancelled,
    };
    let book = read(&cells)?;
    assert_eq!(book.sign(&cancelled, None, DAY, None), []);
    let hints = book.signing_hints(&cancelled, &BTreeSet::new());
    assert!(
        matches!(hints.as_slice(), [EntryHint::RowInUse(8, _)]),
        "{hints:?}"
    );
    let steps = |cells: &Cells| -> Result<Vec<Vec<EntryCell>>> {
        let file = entry_file(
            &read(cells)?,
            &[],
            &[],
            std::slice::from_ref(&cancelled),
            &BTreeSet::new(),
            DAY,
            None,
        );
        let file = file.map_err(|(_, problems)| anyhow::anyhow!("{problems:?}"))?;
        Ok(file.changes)
    };
    let step = steps(&self::cells()?)?;
    let step = step.get(1).context("no step")?;
    assert_eq!(
        step.first(),
        Some(&EntryCell::Text("Delete the row".to_owned()))
    );
    assert_eq!(step.get(2), Some(&EntryCell::Number(8.into())));
    let why = step.last().map_or_else(String::new, ToString::to_string);
    assert!(why.starts_with("The contract was cancelled."), "{why}");
    let step = steps(&cells)?;
    let what = step
        .get(1)
        .and_then(|step| step.first())
        .map(ToString::to_string);
    assert!(
        what.unwrap_or_default()
            .starts_with("Change the formulas in")
    );
    Ok(())
}

#[test]
fn test_supplier_named_needs_one_that_is_clearly_meant() -> Result<()> {
    let mut cells = cells()?;
    set(&mut cells, 4, "Supplier (manual)", "Cork & Nut")?;
    set(&mut cells, 5, "Supplier (manual)", "Cork & Nut East")?;
    let book = read(&cells)?;
    for (name, supplier) in [
        ("ACME", Some("Acme")),
        ("Acme Ltd.", Some("Acme")),
        ("cork&nut", Some("Cork & Nut")),
        ("Cork", None),
        ("Cor", None),
        ("Dune", None),
        ("", None),
    ] {
        assert_eq!(book.supplier_named(name), supplier, "{name}");
    }
    Ok(())
}
