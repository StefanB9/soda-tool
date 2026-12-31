//! Conditions for the workbooks of two years.

use anyhow::{Context, Result};
use proptest::prelude::*;

use super::{HEAD, ROWS, book, conditions, contract, draft, figures, share, term};
use crate::{
    calendar::{date, day, day_text},
    contract::{Contract, Once, day_of},
    entry::{EntryBook, EntryField, read_entry_book, read_workbook_year, years::moved},
    layout::{Value, test_support::Cells},
};

fn conditions_of_2025() -> Result<Cells> {
    let mut sheet = conditions(&ROWS);
    let column = HEAD.iter().position(|head| *head == "Base 2026");
    let column = u32::try_from(column.context("no such column")?)? + 1;
    sheet.0.entry((3, column)).or_default().value = Value::Text("Base 2025".to_owned());
    Ok(sheet)
}

/// The same workbook a year before.
fn last_book() -> Result<EntryBook> {
    let mut own = figures();
    for cell in own.0.values_mut() {
        if cell.value == Value::Text("PV 2025".to_owned()) {
            cell.value = Value::Text("PV 2024".to_owned());
        }
    }
    Ok(read_entry_book(&conditions_of_2025()?, &own)?)
}

#[test]
fn test_the_year_is_in_the_headers() -> Result<()> {
    assert_eq!(read_workbook_year(&conditions(&ROWS)), Some(2026));
    assert_eq!(read_workbook_year(&conditions_of_2025()?), Some(2025));
    assert_eq!(read_workbook_year(&figures()), None);
    Ok(())
}

#[test]
fn test_a_draft_keeps_its_number_and_moves_its_period() -> Result<()> {
    let (last, this) = (last_book()?, book()?);
    let mut own = draft()?;
    own.set(EntryField::ContractYear, "2025");
    for (field, text) in [
        (EntryField::From, day(2025, 2, 1)),
        (EntryField::Until, day(2025, 2, 28)),
        (EntryField::Due, day(2025, 3, 31)),
    ] {
        own.set(field, &day_text(text.context("a day")?));
    }
    let new = last.draft_for(&this, &own, None);
    let days = [EntryField::From, EntryField::Until, EntryField::Due];
    let days = days.map(|field| new.get(field).and_then(day_of).and_then(date));
    let expected = [(2026, 2, 1), (2026, 2, 28), (2026, 3, 31)];
    assert_eq!(days, expected.map(Some));
    let kept = [EntryField::Number, EntryField::ContractYear];
    assert_eq!(
        kept.map(|field| new.get(field)),
        [Some("WKZ-9054"), Some("2025")]
    );
    assert_eq!(this.draft_for(&last, &new, None), own, "and back");
    Ok(())
}

#[test]
fn test_a_contract_that_starts_in_a_year_is_valid_in_all_of_the_next() -> Result<()> {
    let (last, this) = (last_book()?, book()?);
    let contract = Contract {
        from: day(2025, 8, 1),
        until: day(2025, 12, 31),
        ..contract()
    };
    let own = last.prefill(&contract, &term("Newsletter", None, share(3)), "Acme");
    let new = last.draft_for(&this, &own, Some(&contract));
    let days = [EntryField::From, EntryField::Until];
    let days = days.map(|field| new.get(field).and_then(day_of).and_then(date));
    assert_eq!(days, [Some((2026, 1, 1)), Some((2026, 12, 31))]);
    assert_eq!(this.draft_for(&last, &new, Some(&contract)), own);
    Ok(())
}

#[test]
fn test_only_a_row_of_the_same_supplier_is_replaced() -> Result<()> {
    let (last, this) = (last_book()?, book()?);
    let mut own = draft()?;
    let replaced = |own: &crate::entry::EntryDraft| {
        let new = last.draft_for(&this, own, None);
        new.get(EntryField::Replaces).map(str::to_owned)
    };
    own.set(EntryField::Replaces, "WKZ-9050");
    assert_eq!(replaced(&own).as_deref(), Some("WKZ-9050"));
    own.set(EntryField::Replaces, "WKZ-9010");
    assert_eq!(replaced(&own), None, "it is Bolt's");
    own.set(EntryField::Replaces, "WKZ-9099");
    assert_eq!(replaced(&own), None, "there is none");
    Ok(())
}

#[test]
fn test_number_named_needs_exactly_one_signed_row() -> Result<()> {
    let own = book()?;
    assert_eq!(own.number_named("Acme", "data"), Some("WKZ-9051"));
    assert_eq!(own.number_named("Acme", "Shelf"), None, "it is a draft");
    assert_eq!(own.draft_named("Acme", "Shelf"), Some("Temp-0003"));
    assert_eq!(own.draft_named("Acme", "Data"), None, "it is signed");
    assert_eq!(own.number_named("Acme", ""), None);
    assert!(!own.has_ticket("ABC-1"));
    let mut twice = ROWS;
    twice[1][1] = "Data";
    let twice = read_entry_book(&conditions(&twice), &figures())?;
    assert_eq!(twice.number_named("Acme", "Data"), None);
    assert_eq!(own.supplier_with("WKZ-9010"), Some("Bolt"));
    assert_eq!(own.supplier_with("WKZ-9099"), None);
    Ok(())
}

#[test]
fn test_a_contract_says_for_which_years_it_is() {
    let from = |year, until, extended| Contract {
        from: day(year, 1, 1),
        until: day(until, 12, 31),
        extended,
        ..contract()
    };
    let both = |own: &Contract| [2025, 2026].map(|year| own.is_for(year));
    assert_eq!(both(&from(2025, 2025, true)), [Some(true); 2]);
    assert_eq!(both(&from(2025, 2025, false)), [Some(true), Some(false)]);
    assert_eq!(both(&from(2026, 2026, true)), [Some(false), Some(true)]);
    let mut own = from(2025, 2025, true);
    own.until = None;
    assert_eq!(both(&own), [None; 2]);
    // An invoice date says it better.
    let mut once = term("Shelf", None, share(3));
    once.once = Some(Once {
        date: String::new(),
        due: day(2026, 3, 31),
        from: None,
        until: None,
    });
    own.terms.push(once);
    assert_eq!(both(&own), [Some(false), Some(true)]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_a_moved_day_stays_in_its_month(
        year in 2020_u16..2040, start in 0_u32..365, years in -3_i32..=3,
    ) {
        let own = day(year, 1, 1).map(|first| first + start);
        let new = own.and_then(|own| moved(&day_text(own), years));
        let new = new.as_deref().and_then(day_of).and_then(date);
        let (Some((year, month, _)), Some((new_year, new_month, _))) = (own.and_then(date), new)
        else {
            return Err(TestCaseError::fail("no day"));
        };
        prop_assert_eq!((i32::from(new_year), new_month), (i32::from(year) + years, month));
    }
}
