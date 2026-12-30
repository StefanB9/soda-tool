use std::collections::BTreeSet;

use anyhow::{Context, Result};

use super::{HEAD, ROWS, book, conditions, contract, draft, figures, share, term};
use crate::{
    entry::{
        CellChange, EntryBook, EntryDraft, EntryField, EntryHint, EntryProblem, Numbers,
        SignedDraft, Signing, entry_file, read_entry_book,
    },
    layout::{Value, test_support::Cells},
};

const DAY: u32 = 20_800;

fn none() -> BTreeSet<String> {
    BTreeSet::new()
}

/// A complete draft of Acme that takes over a row.
fn over(number: &str, name: &str) -> Result<EntryDraft> {
    let mut own = draft()?;
    own.set(EntryField::Number, number);
    own.set(EntryField::Description, name);
    Ok(own)
}

fn shown(changes: &[CellChange]) -> Vec<String> {
    let line = |one: &CellChange| format!("{} {}: {} > {}", one.row, one.header, one.old, one.new);
    changes.iter().map(line).collect()
}

/// The workbook with other texts in the row of WKZ-9050.
fn changed(cells: &[(&str, &str)]) -> Result<EntryBook> {
    let mut sheet: Cells = conditions(&ROWS);
    for (header, text) in cells {
        let column = HEAD.iter().position(|head| head == header);
        let column = u32::try_from(column.context("no such column")?)? + 1;
        let cell = sheet.0.entry((5, column)).or_default();
        cell.value = text
            .parse()
            .map_or_else(|_| Value::Text((*text).to_owned()), Value::Number);
    }
    Ok(read_entry_book(&sheet, &figures())?)
}

#[test]
fn test_reuse_numbers_takes_that_of_exactly_the_same_name() -> Result<()> {
    let book = book()?;
    let named = |name: &str| book.prefill(&contract(), &term(name, None, share(3)), "Acme");
    let mut unsigned = named("Data");
    unsigned.set(EntryField::Signed, "no");
    let mut replacing = named("Data");
    replacing.set(EntryField::Replaces, "WKZ-9050");
    let mut other = named("Data");
    other.set(EntryField::Supplier, "Dune");
    let mut drafts = [
        named(" marketing  RABATT"),
        named("Marketing Discount"),
        named("Shelf"),
        unsigned,
        replacing,
        other,
        named("Data"),
    ];
    book.reuse_numbers(&mut drafts, |_| false);
    let found = drafts.each_ref().map(|own| {
        let both = [EntryField::Number, EntryField::Replaces];
        both.map(|field| own.get(field).unwrap_or_default())
    });
    let expected = [
        ["WKZ-9050", "WKZ-9050"],
        // Only alike; a draft's row; an unsigned contract.
        ["", ""],
        ["", ""],
        ["", ""],
        // It was decided that it gets a new number.
        ["", "WKZ-9050"],
        ["", ""],
        ["WKZ-9051", "WKZ-9051"],
    ];
    assert_eq!(found, expected);
    Ok(())
}

#[test]
fn test_reuse_numbers_gives_none_twice() -> Result<()> {
    let book = book()?;
    let data = || book.prefill(&contract(), &term("Data", None, share(3)), "Acme");
    let mut drafts = [data(), data()];
    book.reuse_numbers(&mut drafts, |_| false);
    let found = drafts.each_ref().map(|own| own.get(EntryField::Number));
    assert_eq!(found, [Some("WKZ-9051"), None]);
    let mut taken = [data()];
    book.reuse_numbers(&mut taken, |id| id == "WKZ-9051");
    assert_eq!(taken[0].get(EntryField::Number), None);
    // Two rows with the name: the user chooses.
    let mut rows = ROWS.to_vec();
    rows[1][1] = "Data";
    let book = read_entry_book(&conditions(&rows), &figures())?;
    let mut drafts = [data()];
    book.reuse_numbers(&mut drafts, |_| false);
    assert_eq!(drafts[0].get(EntryField::Number), None);
    Ok(())
}

#[test]
fn test_reusable_rows_have_the_name_or_no_invoice() -> Result<()> {
    let book = book()?;
    let own = book.prefill(&contract(), &term("Data", None, share(3)), "Acme");
    let ids = |invoiced: &[&str]| -> Vec<String> {
        let invoiced = invoiced.iter().map(|id| (*id).to_owned()).collect();
        let rows = book.reusable(&own, &invoiced).into_iter();
        rows.map(|row| row.id().to_owned()).collect()
    };
    assert_eq!(ids(&[]), ["WKZ-9051", "BON-9040", "WKZ-9050", "WKZ-9053"]);
    let invoiced = ["WKZ-9050", "WKZ-9051", "BON-9040"];
    assert_eq!(ids(&invoiced), ["WKZ-9051", "WKZ-9053"]);
    Ok(())
}

#[test]
fn test_check_allows_the_number_of_a_row_that_is_overwritten() -> Result<()> {
    let book = book()?;
    let numbers = Numbers::default();
    let invoiced = BTreeSet::from(["WKZ-9050".to_owned()]);
    let takes = |id: &str, row| EntryHint::TakesOver(id.to_owned(), row);

    let check = book.check(&over("WKZ-9051", "Newsletter")?, &numbers, &invoiced);
    assert_eq!(
        (check.problems, check.hints),
        (vec![], vec![takes("WKZ-9051", 6)])
    );

    let mut same = over("WKZ-9050", "marketing rabatt")?;
    same.set(EntryField::Replaces, "WKZ-9050");
    let check = book.check(&same, &numbers, &invoiced);
    let postings = EntryHint::NewTerms("WKZ-9050".to_owned());
    assert_eq!(
        (check.problems, check.hints),
        (vec![], vec![takes("WKZ-9050", 5), postings])
    );

    let check = book.check(&over("WKZ-9050", "Newsletter")?, &numbers, &invoiced);
    let problem = EntryProblem::InvoicedNumber("WKZ-9050".to_owned());
    assert_eq!(check.problems, [problem]);

    // Bolt has it.
    let check = book.check(&over("WKZ-9010", "Newsletter")?, &numbers, &none());
    assert_eq!(check.problems, [EntryProblem::Used("WKZ-9010".to_owned())]);
    Ok(())
}

#[test]
fn test_file_overwrites_the_row_and_cancels_nothing() -> Result<()> {
    let book = changed(&[
        ("Growth level 2", "100"),
        ("Discount level 2", "0.05"),
        ("Condition to be not considered", "46100"),
        ("Comment consideration", "Cancel, Old"),
    ])?;
    let mut own = over("WKZ-9050", "Newsletter")?;
    own.set(EntryField::Replaces, "WKZ-9050");
    let mut new = draft()?;
    new.set(EntryField::Description, "Shelf");
    let file = entry_file(&book, &[new, own], &[], &[], &BTreeSet::new(), DAY, None);
    let file = file.map_err(|(index, problems)| anyhow::anyhow!("{index}: {problems:?}"))?;
    let steps: Vec<String> = file
        .changes
        .iter()
        .skip(1)
        .map(|step| {
            let cells: Vec<String> = step.iter().map(ToString::to_string).collect();
            cells.join("|")
        })
        .collect();
    assert_eq!(steps.len(), 6, "{steps:#?}");
    let first = steps.first().context("no step")?;
    assert!(
        first.starts_with("Paste line 2 of \"New rows\" over row 5: Paste Special with Formulas"),
        "{first}"
    );
    assert!(first.contains("|WKZ-9050|"), "{first}");
    // What the new terms leave empty.
    for header in [
        "Condition to be not considered",
        "Comment consideration",
        "Growth level 2",
        "Discount level 2",
    ] {
        let own = steps.iter().skip(1).take(4);
        let mut own = own.filter(|step| step.contains(header));
        assert!(own.next().is_some(), "{header}: {steps:#?}");
    }
    let last = steps.last().context("no step")?;
    assert!(
        last.contains("Insert 1 copy") && last.contains("line 3 of"),
        "{last}"
    );
    let ids: Vec<_> = file
        .rows
        .iter()
        .skip(1)
        .filter_map(|row| row.get(1))
        .collect();
    assert_eq!(
        ids.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["WKZ-9050", "WKZ-9054"]
    );
    Ok(())
}

#[test]
fn test_take_over_changes_are_gone_once_it_is_pasted() -> Result<()> {
    let mut own = over("WKZ-9050", "Marketing Rabatt")?;
    own.set(EntryField::ContractYear, "2025");
    let changes = book()?.take_over_changes(&own);
    assert_eq!(shown(&changes), ["5 Discount level 1: 2% > 3%"]);
    let pasted = changed(&[("Discount level 1", "0.03")])?;
    assert_eq!(pasted.take_over_changes(&own), []);
    // A new row has none.
    assert_eq!(book()?.take_over_changes(&draft()?), []);
    Ok(())
}

#[test]
fn test_take_over_changes_keep_the_ticket_and_the_day_of_a_draft() -> Result<()> {
    let book = changed(&[
        ("Link to CCH", "ABC-1"),
        ("JV SIGNED", "no"),
        ("agreed / draft", "draft"),
        ("status of agreement (categorisation)", "probable"),
        ("Condition to be not considered", "46000"),
        ("Comment consideration", "Not Signed Yet"),
    ])?;
    let mut own = over("WKZ-9050", "Marketing Rabatt")?;
    for (field, text) in [
        (EntryField::ContractYear, "2025"),
        (EntryField::Grants, "2%"),
        (EntryField::Signed, "no"),
    ] {
        own.set(field, text);
    }
    assert_eq!(book.take_over_changes(&own), []);
    Ok(())
}

#[test]
fn test_sign_gives_a_row_with_another_name_the_new_one() -> Result<()> {
    let book = book()?;
    let sign = |id: &str| {
        let signed = SignedDraft {
            draft: "Temp-0003".to_owned(),
            signing: Signing::Keeps(id.to_owned()),
        };
        shown(&book.sign(&signed, None, DAY, None))
    };
    let changes = sign("WKZ-9051");
    // The draft's row has the new name already.
    assert_eq!(
        changes.first().map(String::as_str),
        Some("8 Condition ID: Temp-0003 > WKZ-9051")
    );
    Ok(())
}

#[test]
fn test_overwriting_keeps_how_a_row_finds_its_figures() -> Result<()> {
    let marker = "Marker PV Share from Manual Entries";
    let identifier = "Identifier (for match only)";
    let book = changed(&[(marker, "yes"), (identifier, "9100")])?;
    let mut own = over("WKZ-9050", "Marketing Rabatt")?;
    for (field, text) in [
        (EntryField::ContractYear, "2025"),
        (EntryField::Grants, "2%"),
        (EntryField::Identifier, "9100"),
    ] {
        own.set(field, text);
    }
    // The number stays one, and the mark belongs to the same figures.
    assert_eq!(shown(&book.take_over_changes(&own)), [""; 0]);
    let written = |own: &EntryDraft| -> Result<Vec<String>> {
        let file = entry_file(
            &book,
            std::slice::from_ref(own),
            &[],
            &[],
            &BTreeSet::new(),
            DAY,
            None,
        );
        let file = file.map_err(|(index, problems)| anyhow::anyhow!("{index}: {problems:?}"))?;
        let row = file.rows.get(1).context("no row")?;
        let cells = HEAD.iter().zip(row);
        let cells = cells.filter(|(head, _)| [marker, identifier].contains(head));
        Ok(cells.map(|(_, cell)| cell.to_string()).collect())
    };
    assert_eq!(written(&own)?, ["", ""]);
    own.set(EntryField::Identifier, "Total");
    let changes = shown(&book.take_over_changes(&own));
    assert_eq!(
        changes,
        [
            format!("5 {identifier}: 9100 > Total"),
            format!("5 {marker}: yes > ")
        ]
    );
    assert_eq!(written(&own)?, ["Total", ""]);
    Ok(())
}
