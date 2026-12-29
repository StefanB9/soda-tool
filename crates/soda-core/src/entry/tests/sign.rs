use std::collections::BTreeSet;

use anyhow::{Context, Result};
use rust_decimal::Decimal;

use super::{HEAD, ROWS, conditions, contract, draft, figures, share, term};
use crate::{
    contract::Contract,
    entry::{
        CellChange, EntryBook, EntryCell, EntryHint, EntryProblem, Numbers, SignedDraft, Signing,
        entry_file, read_entry_book,
    },
    layout::{Formula, Value, test_support::Cells},
};

const DAY: u32 = 20_800;

fn set(cells: &mut Cells, row: u32, header: &str, value: &str) -> Result<()> {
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
fn cells() -> Result<Cells> {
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

fn read(cells: &Cells) -> Result<EntryBook> {
    Ok(read_entry_book(cells, &figures())?)
}

/// A book whose draft is named like the signed row 5.
fn renewed() -> Result<EntryBook> {
    let mut cells = cells()?;
    set(&mut cells, 8, "Description (on JV)", " marketing  RABATT")?;
    read(&cells)
}

fn keeps(id: &str) -> SignedDraft {
    SignedDraft {
        draft: "Temp-0003".to_owned(),
        signing: Signing::Keeps(id.to_owned()),
    }
}

fn becomes(number: &str, replaces: Option<&str>) -> SignedDraft {
    SignedDraft {
        draft: "Temp-0003".to_owned(),
        signing: Signing::Becomes {
            number: number.to_owned(),
            replaces: replaces.map(str::to_owned),
        },
    }
}

fn shown(changes: &[CellChange]) -> Vec<String> {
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

const COUNTS: [&str; 5] = [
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
fn test_unmatched_rows_count_and_have_no_draft() -> Result<()> {
    let ids = |book: &EntryBook| -> Vec<String> {
        let rows = book.unmatched("Acme").into_iter();
        rows.map(|row| row.id().to_owned()).collect()
    };
    assert_eq!(ids(&renewed()?), ["BON-9040", "WKZ-9051", "WKZ-9053"]);
    let mut cells = cells()?;
    set(&mut cells, 4, "Condition to be not considered", "45700")?;
    assert_eq!(ids(&read(&cells)?), ["WKZ-9050", "WKZ-9051", "WKZ-9053"]);
    Ok(())
}

#[test]
fn test_sign_gives_the_terms_to_the_row_with_the_same_name() -> Result<()> {
    let book = renewed()?;
    let changes = book.sign(&keeps("WKZ-9050"), None, DAY);
    // Its number, its name and what is the same stay.
    assert_eq!(shown(&changes), ["5 Discount level 1: 2% > 1%"]);
    assert!(changes.iter().all(|change| change.id == "WKZ-9050"));
    Ok(())
}

#[test]
fn test_sign_clears_terms_but_no_other_cells() -> Result<()> {
    let mut cells = cells()?;
    set(&mut cells, 5, "Growth level 2", "500")?;
    set(&mut cells, 5, "Discount level 2", "0.05")?;
    set(&mut cells, 8, "Match Manual Entries", "")?;
    set(&mut cells, 8, "Identifier (for match only)", "")?;
    set(&mut cells, 8, "PoP until", "46203")?;
    // A column that the app does not know.
    set(&mut cells, 3, "Marker", "Remark")?;
    cells.0.entry((10, 4)).or_default().formula = None;
    for row in [5, 8] {
        cells.0.entry((row, 4)).or_default().formula = None;
    }
    cells.0.entry((8, 4)).or_default().value = Value::Text("by mail".to_owned());
    let changes = read(&cells)?.sign(&keeps("WKZ-9050"), None, DAY);
    let expected = [
        "5 Remark: 1 > by mail",
        "5 Description (on JV): Marketing Rabatt > Shelf",
        "5 PoP until: 31.12.2026 > 30.06.2026",
        "5 Growth level 2: 500 > ",
        "5 Discount level 1: 2% > 1%",
        "5 Discount level 2: 5% > ",
    ];
    assert_eq!(shown(&changes), expected);
    Ok(())
}

#[test]
fn test_sign_gives_the_draft_a_number() -> Result<()> {
    let book = read(&cells()?)?;
    let changes = book.sign(&becomes("WKZ-9054", None), None, DAY);
    let mut expected = vec!["8 Condition ID: Temp-0003 > WKZ-9054"];
    expected.extend(COUNTS);
    assert_eq!(shown(&changes), expected);
    let changes = book.sign(&becomes("WKZ-9054", Some("WKZ-9051")), None, DAY);
    let cancelled = [
        "6 status of agreement (categorisation): certain > old",
        "6 Condition to be not considered:  > 13.12.2026",
        "6 Comment consideration:  > Cancel, Old",
    ];
    assert_eq!(shown(&changes)[6..], cancelled);
    assert_eq!(book.sign(&keeps("other"), None, DAY), []);
    Ok(())
}

#[test]
fn test_sign_prefers_the_signed_contract() -> Result<()> {
    let own = Contract {
        part: 1,
        terms: vec![
            term("Marketing Rabatt", None, share(4)),
            term("Shelf", None, share(7)),
        ],
        ..contract()
    };
    let book = renewed()?;
    let found = book.term_of("Temp-0003", &own).context("no term")?;
    assert_eq!(found.offer, share(4));
    let changes = book.sign(&keeps("WKZ-9050"), Some((&own, found)), DAY);
    let expected = [
        "5 (valid) contract year in SODA: 2025 > 2026",
        "5 Discount level 1: 2% > 4%",
    ];
    assert_eq!(shown(&changes), expected);
    let since = book.changed_since_draft("Temp-0003", &own, found);
    let expected = [
        "8 (valid) contract year in SODA: 2025 > 2026",
        "8 Discount level 1: 1% > 4%",
    ];
    assert_eq!(shown(&since), expected);
    let twice = Contract {
        part: 1,
        terms: vec![own.terms[0].clone(), own.terms[0].clone()],
        ..contract()
    };
    assert_eq!(book.term_of("Temp-0003", &twice), None, "not clear");
    Ok(())
}

#[test]
fn test_signing_hints_name_postings_and_formulas() -> Result<()> {
    let mut cells = cells()?;
    for ((row, column), formula) in [
        (
            (5, 34),
            "SUM(A1:A20)+\"B8\"+XB8(1)+Other!C8+'No 8'!B8+B80+T8",
        ),
        ((6, 35), "IF($C$8<>\"\",1,2)"),
        ((8, 36), "B8"),
        ((7, 34), "'Combined - Details'!D8*2"),
    ] {
        cells.0.entry((row, column)).or_default().formula = Some(Formula::Own(formula.to_owned()));
    }
    let book = read(&cells)?;
    let invoiced = BTreeSet::from(["WKZ-9050".to_owned()]);
    let hints = book.signing_hints(&keeps("WKZ-9050"), &invoiced);
    let expected = [
        EntryHint::NewTerms("WKZ-9050".to_owned()),
        EntryHint::RowInUse(8, vec!["AH5".into(), "AI6".into(), "AH7".into()]),
    ];
    assert_eq!(hints, expected);
    let texts: Vec<String> = hints.iter().map(ToString::to_string).collect();
    assert_eq!(
        texts,
        [
            "SAP has postings of this year for WKZ-9050. The new terms count for the whole year.",
            "Formulas in AH5, AI6, AH7 use row 8, so it must not be deleted before they are \
             changed.",
        ]
    );
    let hints = book.signing_hints(&becomes("WKZ-9054", Some("WKZ-9050")), &invoiced);
    assert_eq!(hints, [EntryHint::Invoiced("WKZ-9050".to_owned())]);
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
    assert_eq!(of(&cells)?, None);
    Ok(())
}

#[test]
fn test_file_deletes_rows_after_the_changes_and_before_new_ones() -> Result<()> {
    let book = renewed()?;
    let signed = [keeps("WKZ-9050")];
    let changes = book.sign(&signed[0], None, DAY);
    let new = draft()?;
    let file = entry_file(&book, &[new], &changes, &signed, DAY);
    let file = file.map_err(|(index, problems)| anyhow::anyhow!("{index}: {problems:?}"))?;
    let steps: Vec<String> = file.changes[1..]
        .iter()
        .map(|row| {
            let cells: Vec<String> = row.iter().map(ToString::to_string).collect();
            cells.join("|")
        })
        .collect();
    let [change, delete, insert] = steps.as_slice() else {
        anyhow::bail!("{steps:?}");
    };
    assert!(change.ends_with("Takes over the terms of Temp-0003"));
    assert_eq!(
        delete,
        "Delete the row|Combined - Details|8|||Temp-0003|||Signed as WKZ-9050. If #REF! appears \
         anywhere, undo it"
    );
    // Row 8 is gone, so the others are one higher.
    assert!(insert.contains("1 copy of row 9 below row 7"), "{insert}");
    Ok(())
}

#[test]
fn test_file_keeps_a_row_that_formulas_use() -> Result<()> {
    let mut cells = cells()?;
    cells.0.entry((6, 35)).or_default().formula = Some(Formula::Own("C8".to_owned()));
    let book = read(&cells)?;
    let file = entry_file(&book, &[], &[], &[keeps("WKZ-9050")], DAY);
    let file = file.map_err(|(index, problems)| anyhow::anyhow!("{index}: {problems:?}"))?;
    let step = file.changes.get(1).context("no step")?;
    let what = step.first().map(ToString::to_string);
    assert_eq!(
        what.as_deref(),
        Some("Change the formulas in AI6, then delete the row")
    );
    assert_eq!(step.get(2), Some(&EntryCell::Number(8.into())));
    Ok(())
}

#[test]
fn test_signed_row_gets_the_ticket_of_its_draft() -> Result<()> {
    let mut cells = cells()?;
    set(&mut cells, 8, "Description (on JV)", "Marketing Rabatt")?;
    set(&mut cells, 5, "Link to CCH", "ABC-1")?;
    set(&mut cells, 8, "Link to CCH", "")?;
    let ticket = |cells: &Cells| -> Result<Option<CellChange>> {
        let changes = read(cells)?.sign(&keeps("WKZ-9050"), None, DAY).into_iter();
        let mut changes = changes;
        Ok(changes.find(|one| one.header == "Link to CCH"))
    };
    assert_eq!(ticket(&cells)?, None, "the draft has none");
    set(&mut cells, 8, "Link to CCH", "ABC-2")?;
    let change = ticket(&cells)?.context("no change")?;
    assert_eq!(change.new, EntryCell::Text("ABC-2".to_owned()));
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
    assert_eq!(book.sign(&cancelled, None, DAY), []);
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
            DAY,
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
