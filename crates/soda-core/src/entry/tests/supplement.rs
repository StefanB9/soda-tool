//! New rows for supplementary agreements.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use rust_decimal::Decimal;

use super::{HEAD, ROWS, book, conditions, contract, draft, figures, term};
use crate::{
    calculate::Invoicing,
    calendar::day,
    contract::{Contract, ContractTerm, Offer, Once, Supplement},
    entry::{EntryBook, EntryDraft, EntryField, EntryProblem, Numbers, read_entry_book},
    layout::{Value, test_support::Cells},
};

/// An agreement about an amount in the first or second quarter.
fn agreement(name: &str, quarter: u8) -> (Contract, ContractTerm) {
    let month = 3 * quarter;
    let due = day(2026, month, if quarter == 1 { 31 } else { 30 });
    let mut own = term(name, None, Offer::Amount(Decimal::from(500)));
    own.invoicing = Some(Invoicing::OneOff(Some(quarter)));
    own.once = Some(Once {
        date: String::new(),
        due,
        from: day(2026, month - 2, 1),
        until: due,
    });
    let contract = Contract {
        from: day(2026, month - 2, 1),
        until: due,
        extended: false,
        supplement: Some(Supplement {
            number: Some("2".to_owned()),
        }),
        ..contract()
    };
    (contract, own)
}

fn filled(book: &EntryBook, name: &str, quarter: u8) -> EntryDraft {
    let (contract, term) = agreement(name, quarter);
    book.prefill(&contract, &term, "Acme")
}

/// The workbook, in which the row of WKZ-9050 or Temp-0003 is a one-off.
fn one_offs(rows: &[(u32, &str, i64)]) -> Result<EntryBook> {
    let mut sheet: Cells = conditions(&ROWS);
    for (row, name, day) in rows {
        for (header, value) in [
            ("Description (on JV)", Value::Text((*name).to_owned())),
            ("Invoicing", Value::Text("one-off".to_owned())),
            ("Condition date (one-off)", Value::Number((*day).into())),
        ] {
            let column = HEAD.iter().position(|head| *head == header);
            let column = u32::try_from(column.context("no such column")?)? + 1;
            sheet.0.entry((*row, column)).or_default().value = value;
        }
    }
    Ok(read_entry_book(&sheet, &figures())?)
}

const MARCH: i64 = 46_112;

#[test]
fn test_prefill_has_the_date_and_its_quarter() -> Result<()> {
    let own = filled(&book()?, "Shelf budget", 2);
    let expected = [
        (EntryField::Description, "Shelf budget"),
        (EntryField::Grants, "500.00"),
        (EntryField::Invoicing, "one-off"),
        (EntryField::Due, "30.06.2026"),
        (EntryField::From, "01.04.2026"),
        (EntryField::Until, "30.06.2026"),
        (EntryField::Validity, "only 2026"),
        (EntryField::ContractYear, "2026"),
    ];
    for (field, text) in expected {
        assert_eq!(own.get(field), Some(text), "{field:?}");
    }
    Ok(())
}

#[test]
fn test_an_agreement_never_gets_the_number_of_the_same_name() -> Result<()> {
    let book = one_offs(&[(5, "Shelf budget", MARCH)])?;
    let invoiced = BTreeSet::from(["WKZ-9050".to_owned()]);
    for quarter in [1, 2] {
        let mut drafts = [filled(&book, "Shelf budget", quarter)];
        book.reuse_numbers(&mut drafts, |_| false);
        assert_eq!(drafts[0].get(EntryField::Number), None, "Q{quarter}");
    }
    // It was invoiced, and the same name with another date is no reason.
    let mut own = filled(&book, "Shelf budget", 2);
    let reusable = book.reusable(&own, &invoiced);
    assert!(reusable.iter().all(|row| row.id() != "WKZ-9050"));
    own.set(EntryField::Number, "WKZ-9050");
    let check = book.check(&own, &Numbers::new(std::iter::empty()), &invoiced);
    let refused = EntryProblem::InvoicedNumber("WKZ-9050".to_owned());
    assert!(check.problems.contains(&refused), "{check:?}");
    Ok(())
}

#[test]
fn test_name_apart_adds_the_quarter_only_if_needed() -> Result<()> {
    let book = one_offs(&[(5, "Shelf budget", MARCH)])?;
    let named = |name: &str, contract: &Contract, term: &ContractTerm, others: &[&str]| {
        let mut own = book.prefill(contract, term, "Acme");
        own.set(EntryField::Description, name);
        book.name_apart(&mut own, contract, term, others.iter().copied());
        own.get(EntryField::Description)
            .unwrap_or_default()
            .to_owned()
    };
    let (second, term) = agreement("Shelf budget", 2);
    assert_eq!(
        named("Shelf budget", &second, &term, &[]),
        "Shelf budget - Q2"
    );
    assert_eq!(
        named("Fair budget", &second, &term, &["Other"]),
        "Fair budget"
    );
    for other in [" fair  Budget", "Fair budget - Q1"] {
        assert_eq!(
            named("Fair budget", &second, &term, &[other]),
            "Fair budget - Q2"
        );
    }
    // It says so already.
    let own = "Shelf budget Q2";
    assert_eq!(named(own, &second, &term, &[own]), own);
    // The date does not show a quarter.
    let mut within = term.clone();
    if let Some(once) = &mut within.once {
        once.due = day(2026, 5, 31);
    }
    let own = "Shelf budget";
    assert_eq!(named(own, &second, &within, &[own]), own);
    // Two dates of the same agreement.
    let twice = Contract {
        terms: vec![term.clone(), term.clone()],
        ..second
    };
    assert_eq!(named("Fair budget", &twice, &term, &[]), "Fair budget - Q2");
    Ok(())
}

#[test]
fn test_signing_keeps_agreements_apart_by_their_dates() -> Result<()> {
    // The draft's row is the eighth.
    let same = one_offs(&[(5, "Shelf", MARCH), (8, "Shelf", MARCH)])?;
    let ids = |rows: Vec<&crate::entry::EntryRow>| -> Vec<String> {
        rows.into_iter().map(|row| row.id().to_owned()).collect()
    };
    assert_eq!(ids(same.same_named("Temp-0003")), ["WKZ-9050"]);
    let other = one_offs(&[(5, "Shelf", MARCH), (8, "Shelf", MARCH + 91)])?;
    let none: [String; 0] = [];
    assert_eq!(ids(other.same_named("Temp-0003")), none);
    assert_eq!(ids(other.similar_named("Temp-0003")), none);
    // Nor does the contract of another date belong to the draft.
    let (first, term) = agreement("Shelf", 1);
    let first = Contract {
        terms: vec![term],
        ..first
    };
    assert!(same.term_of("Temp-0003", &first).is_some());
    assert!(other.term_of("Temp-0003", &first).is_none());
    Ok(())
}

#[test]
fn test_a_complete_agreement_has_no_problems() -> Result<()> {
    let book = book()?;
    let mut own = draft()?;
    let filled = filled(&book, "Shelf budget", 1);
    for (field, text) in filled.iter() {
        own.set(field, text);
    }
    let check = book.check(&own, &Numbers::new(std::iter::empty()), &BTreeSet::new());
    assert_eq!(check.problems, []);
    Ok(())
}

#[test]
fn test_conditions_of_an_annex_have_the_agreements_number() -> Result<()> {
    let (contract, mut term) = agreement("Shelf fee", 2);
    let without = filled(&book()?, "Shelf fee", 2);
    assert_eq!(without.get(EntryField::Comment), None);
    let contract = Contract {
        from: day(2026, 1, 1),
        until: day(2026, 12, 31),
        ..contract
    };
    term.once = None;
    term.invoicing = Some(Invoicing::Quarterly);
    term.currency = String::new();
    let own = book()?.prefill(&contract, &term, "Acme");
    for (field, text) in [
        (EntryField::Comment, "2"),
        (EntryField::From, "01.01.2026"),
        (EntryField::Until, "31.12.2026"),
        (EntryField::Validity, "only 2026"),
        (EntryField::Invoicing, "quarterly"),
        (EntryField::Currency, "EUR"),
    ] {
        assert_eq!(own.get(field), Some(text), "{field:?}");
    }
    assert_eq!(own.get(EntryField::Due), None);
    Ok(())
}
