use std::collections::BTreeSet;

use anyhow::{Context, Result};
use proptest::prelude::*;

use super::{
    ROWS, conditions, contract, draft, share,
    sign::{COUNTS, DAY, becomes, cells, keeps, read, renewed, set, shown},
    term,
};
use crate::{
    contract::Contract,
    entry::{CellChange, EntryBook, EntryHint, EntryRow, SignedDraft, entry_file},
    layout::{Formula, Value, test_support::Cells},
};

const STATUS: &str = "status of agreement (categorisation)";

fn ids(rows: Vec<&EntryRow>) -> Vec<&str> {
    rows.into_iter().map(EntryRow::id).collect()
}

/// The steps of a file as lines.
fn steps(
    book: &EntryBook,
    changes: &[CellChange],
    signed: &[SignedDraft],
    deleted: &[&str],
) -> Result<Vec<String>> {
    let deleted = deleted.iter().map(|id| (*id).to_owned()).collect();
    let file = entry_file(book, &[], changes, signed, &deleted, DAY, None);
    let file = file.map_err(|(index, problems)| anyhow::anyhow!("{index}: {problems:?}"))?;
    let lines = file.changes.iter().skip(1).map(|row| {
        let cells: Vec<String> = row.iter().map(ToString::to_string).collect();
        cells.join("|")
    });
    Ok(lines.collect())
}

#[test]
fn test_counting_rows_are_signed_and_no_calculations() -> Result<()> {
    let mut cells = cells()?;
    set(&mut cells, 6, STATUS, "improbable")?;
    set(&mut cells, 7, "Validity", "only 2026")?;
    let book = read(&cells)?;
    let rows = book.counting("Acme");
    assert_eq!(ids(rows.clone()), ["BON-9040", "WKZ-9050", "WKZ-9053"]);
    let permanent: Vec<bool> = rows.iter().map(|row| row.is_permanent()).collect();
    assert_eq!(permanent, [true, true, false]);
    assert_eq!(ids(book.improbable("Acme")), ["WKZ-9051"]);
    assert_eq!(ids(book.counting("Bolt")), ["WKZ-9010"]);
    Ok(())
}

#[test]
fn test_a_row_becomes_improbable_and_counts_again() -> Result<()> {
    let mut cells = cells()?;
    let book = read(&cells)?;
    let changes = book.make_improbable("WKZ-9051");
    assert_eq!(
        shown(&changes),
        ["6 status of agreement (categorisation): certain > improbable"]
    );
    assert_eq!(book.count_again("WKZ-9051"), [], "it does already");
    let lines = steps(&book, &changes, &[], &[])?;
    let line = lines.first().context("no step")?;
    assert!(line.ends_with("|A draft takes its place until it is signed"));
    set(&mut cells, 6, STATUS, "improbable")?;
    let book = read(&cells)?;
    let changes = book.count_again("WKZ-9051");
    assert_eq!(
        shown(&changes),
        ["6 status of agreement (categorisation): improbable > certain"]
    );
    let lines = steps(&book, &changes, &[], &[])?;
    let line = lines.first().context("no step")?;
    assert!(line.ends_with("|The draft was cancelled, so it counts again"));
    assert_eq!(book.make_improbable("other"), []);
    Ok(())
}

#[test]
fn test_dropped_rows_have_no_draft_and_can_be_improbable() -> Result<()> {
    assert_eq!(
        ids(renewed()?.dropped("Acme")),
        ["BON-9040", "WKZ-9051", "WKZ-9053"]
    );
    let mut cells = cells()?;
    set(&mut cells, 4, "Condition to be not considered", "45700")?;
    set(&mut cells, 6, STATUS, "improbable")?;
    set(&mut cells, 7, STATUS, "old")?;
    assert_eq!(ids(read(&cells)?.dropped("Acme")), ["WKZ-9050", "WKZ-9051"]);
    Ok(())
}

#[test]
fn test_sign_gives_the_draft_the_number_of_the_same_name() -> Result<()> {
    let book = renewed()?;
    let changes = book.sign(&keeps("WKZ-9050"), None, DAY, None);
    let mut expected = vec!["8 Condition ID: Temp-0003 > WKZ-9050"];
    expected.extend(COUNTS);
    assert_eq!(shown(&changes), expected);
    assert!(changes.iter().all(|change| change.id == "Temp-0003"));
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
    let changes = shown(&book.sign(&keeps("WKZ-9050"), Some((&own, found)), DAY, None));
    for line in [
        "8 (valid) contract year in SODA: 2025 > 2026",
        "8 Discount level 1: 1% > 4%",
    ] {
        assert!(changes.contains(&line.to_owned()), "{changes:?}");
        let since = shown(&book.changed_since_draft("Temp-0003", &own, found));
        assert!(since.contains(&line.to_owned()), "{since:?}");
    }
    let twice = Contract {
        part: 1,
        terms: vec![own.terms[0].clone(), own.terms[0].clone()],
        ..contract()
    };
    assert_eq!(book.term_of("Temp-0003", &twice), None, "not clear");
    Ok(())
}

/// A column that the app does not know, with typed cells.
fn with_remarks(cells: &mut Cells, remarks: &[(u32, &str)]) -> Result<()> {
    set(cells, 3, "Marker", "Remark")?;
    for row in 4..=10 {
        let own = cells.0.entry((row, 4)).or_default();
        own.formula = None;
        own.value = Value::Empty;
    }
    for (row, text) in remarks {
        cells.0.entry((*row, 4)).or_default().value = Value::Text((*text).to_owned());
    }
    Ok(())
}

#[test]
fn test_signing_hints_name_postings_formulas_and_what_is_lost() -> Result<()> {
    let mut cells = cells()?;
    with_remarks(&mut cells, &[(5, "by mail")])?;
    for ((row, column), formula) in [
        (
            (4, 34),
            "SUM(A1:A20)+\"B5\"+XB5(1)+Other!C5+'No 8'!B5+B50+T5",
        ),
        ((6, 35), "IF($C$5<>\"\",1,2)"),
        ((5, 36), "B5"),
        ((7, 34), "'Combined - Details'!D5*2"),
    ] {
        cells.0.entry((row, column)).or_default().formula = Some(Formula::Own(formula.to_owned()));
    }
    let book = read(&cells)?;
    let invoiced = BTreeSet::from(["WKZ-9050".to_owned()]);
    let hints = book.signing_hints(&keeps("WKZ-9050"), &invoiced);
    let expected = [
        EntryHint::NewTerms("WKZ-9050".to_owned()),
        EntryHint::RowInUse(5, vec!["AH4".into(), "AI6".into(), "AH7".into()]),
        EntryHint::OnlyInOldRow(5, vec![("Remark".to_owned(), "by mail".to_owned())]),
    ];
    assert_eq!(hints, expected);
    let texts: Vec<String> = hints.iter().map(ToString::to_string).collect();
    assert_eq!(
        texts,
        [
            "SAP has postings of this year for WKZ-9050. The new terms count for the whole year.",
            "Formulas in AH4, AI6, AH7 use row 5, so it must not be deleted before they are \
             changed.",
            "Only row 5 has: Remark \"by mail\". Copy it if you still need it, because the row is \
             deleted.",
        ]
    );
    let hints = book.signing_hints(&becomes("WKZ-9054", Some("WKZ-9050")), &invoiced);
    assert_eq!(hints, [EntryHint::Invoiced("WKZ-9050".to_owned())]);
    let row = book.deletion_hints("WKZ-9050");
    assert!(matches!(row.as_slice(), [EntryHint::RowInUse(5, _)]));
    with_remarks(&mut cells, &[(5, "by mail"), (8, "by phone")])?;
    let hints = read(&cells)?.signing_hints(&keeps("WKZ-9050"), &BTreeSet::new());
    assert!(matches!(hints.as_slice(), [EntryHint::RowInUse(5, _)]));
    Ok(())
}

#[test]
fn test_file_deletes_the_old_row_after_the_changes() -> Result<()> {
    let book = renewed()?;
    let signed = [keeps("WKZ-9050")];
    let changes = book.sign(&signed[0], None, DAY, None);
    let lines = steps(&book, &changes, &signed, &[])?;
    assert_eq!(lines.len(), 7);
    assert!(lines[0].ends_with("Temp-0003|WKZ-9050|The draft is signed as WKZ-9050"));
    assert_eq!(
        lines[6],
        "Delete the row|Combined - Details|5|||WKZ-9050|||The row of Temp-0003 has its number \
         now. If #REF! appears anywhere, undo it"
    );
    let file = entry_file(
        &book,
        &[draft()?],
        &changes,
        &signed,
        &BTreeSet::new(),
        DAY,
        None,
    );
    let file = file.map_err(|(index, problems)| anyhow::anyhow!("{index}: {problems:?}"))?;
    let insert = file.changes.last().and_then(|row| row.first());
    let insert = insert.map_or_else(String::new, ToString::to_string);
    // Row 5 is gone, so the others are one higher.
    assert!(insert.contains("1 copy of row 9 below row 7"), "{insert}");
    Ok(())
}

#[test]
fn test_file_deletes_dropped_rows_from_the_bottom_up() -> Result<()> {
    let mut cells = cells()?;
    cells.0.entry((4, 35)).or_default().formula = Some(Formula::Own("C7".to_owned()));
    let book = read(&cells)?;
    let lines = steps(&book, &[], &[], &["WKZ-9051", "WKZ-9053", "gone"])?;
    let [used, free] = lines.as_slice() else {
        anyhow::bail!("{lines:?}");
    };
    assert!(
        used.starts_with("Change the formulas in AI4, then delete the row|"),
        "{used}"
    );
    assert_eq!(
        free,
        "Delete the row|Combined - Details|6|||WKZ-9051|||The new contract does not have it. If \
         #REF! appears anywhere, undo it"
    );
    Ok(())
}

#[test]
fn test_a_number_that_is_there_twice_leads_to_the_old_row() -> Result<()> {
    // The draft got its number, and the old row is still there.
    let mut cells = conditions(&ROWS);
    set(&mut cells, 8, "Condition ID", "WKZ-9050")?;
    let signed = [keeps("WKZ-9050")];
    let book = read(&cells)?;
    assert_eq!(book.rows_with("WKZ-9050"), 2);
    assert_eq!(steps(&book, &[], &signed, &[])?.len(), 0, "not clear");
    set(&mut cells, 5, STATUS, "improbable")?;
    let lines = steps(&read(&cells)?, &[], &signed, &[])?;
    let line = lines.first().context("no step")?;
    assert!(line.starts_with("Delete the row|Combined - Details|5|"));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_no_row_counts_and_is_improbable(
        words in prop::collection::vec("certain|improbable|old|probable", 5),
    ) {
        let run = || -> Result<(Vec<String>, Vec<String>)> {
            let mut cells = cells()?;
            for (row, word) in (4..).zip(&words) {
                set(&mut cells, row, STATUS, word)?;
            }
            let book = read(&cells)?;
            let own = |rows: Vec<&EntryRow>| rows.iter().map(|row| row.id().to_owned()).collect();
            Ok((own(book.counting("Acme")), own(book.improbable("Acme"))))
        };
        let (counting, improbable) = run().map_err(|error| TestCaseError::fail(error.to_string()))?;
        prop_assert!(counting.iter().all(|id| !improbable.contains(id)));
        let old = words.iter().take(4).filter(|word| *word == "old").count();
        prop_assert_eq!(counting.len() + improbable.len() + old, 4);
    }
}
