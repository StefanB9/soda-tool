//! Supplementary agreements.

use anyhow::{Context, Result};
use proptest::prelude::*;
use rust_decimal::Decimal;

use super::{ENGLISH, pages};
use crate::{
    calculate::Invoicing,
    calendar::day,
    contract::{
        Aspect, Contract, ContractBook, ContractCheck, ContractChoices, ContractError, Matching,
        Offer, Once, compare_contract, read_contract_book, read_contracts,
    },
    layout::test_support::Cells,
    output::OutputKind,
};

/// An invented agreement in the usual layout.
pub(super) const SUPPLEMENT: &str = "\
0 | 17 Docusign Envelope ID: 1
56 | 42 Supplementary Agreement No. 2
70 | 42 to the existing Framework Agreement dated 01.02.2020 that remains valid.
96 | 42 I. Parties to the Agreement
122 | 49 ACME ADVANCED LTD | 313 Shop AG
136 | 49 Hill Road 1 | 313 Shop Street 2
165 | 49 - in the following \"Supplier\" | 313 VAT 123
223 | 42 II. Terms and conditions
248 | 48 Title | 222 Shelf budget 2026
274 | 48 Description | 222 The parties agree on a Shelf budget for 2026 of
286 | 222 12.500 €.
312 | 48 Invoicing (please mark with \"x\") | 222 [ x ] Service (via invoice)
333 | 371 1)
337 | 222 [ ] Purchase Price Reduction | 379 (via credit note by supplier)
362 | 48 Invoice Date | 222 31.03.2026
388 | 48 Net Invoice Amount | 222 12.500,00 €
413 | 48 Additional comments | 222 none
434 | 42 1)
438 | 51 In case of \"Purchase Price Reduction\" a report is necessary.
477 | 42 III. Signatures
500 | 42 Place | 118 Hill | 326 Town
520 | 42 Date | 115 16-Mar-2026 | 326 Date";

fn read(text: &str) -> Result<Contract> {
    let mut found = read_contracts(&pages(text)?);
    anyhow::ensure!(found.len() == 1, "{found:?}");
    Ok(found.remove(0)?)
}

fn changed(from: &str, to: &str) -> Result<Contract> {
    anyhow::ensure!(SUPPLEMENT.contains(from), "{from}");
    read(&SUPPLEMENT.replace(from, to))
}

/// The invoice date of the only condition.
fn once(contract: &Contract) -> Result<Once> {
    let term = contract.terms.first().context("no term")?;
    term.once.clone().context("no invoice date")
}

#[test]
fn test_supplement_is_a_one_off() -> Result<()> {
    let own = read(SUPPLEMENT)?;
    assert_eq!(own.supplier.as_deref(), Some("ACME ADVANCED LTD"));
    assert_eq!((own.from, own.until), (day(2026, 1, 1), day(2026, 3, 31)));
    assert!(!own.extended && own.to_read.is_empty(), "{own:?}");
    let supplement = own.supplement.as_ref().context("no supplement")?;
    assert_eq!(supplement.number.as_deref(), Some("2"));
    let once = once(&own)?;
    assert_eq!(once.date, "31.03.2026");
    assert_eq!(once.due, day(2026, 3, 31));
    assert!(!once.is_corrected());
    let [term] = own.terms.as_slice() else {
        anyhow::bail!("{:?}", own.terms);
    };
    assert_eq!(term.name, "Shelf budget 2026");
    assert_eq!(term.offer, Offer::Amount(Decimal::from(12_500)));
    assert_eq!(term.currency, "EUR");
    assert_eq!(term.invoicing, Some(Invoicing::OneOff(Some(1))));
    assert_eq!(term.kind, Some(OutputKind::Service));
    assert!(term.words.iter().any(|line| line.contains("The parties")));
    Ok(())
}

#[test]
fn test_supplement_kind_is_what_is_marked() -> Result<()> {
    let marked = |service: &str, reduction: &str| -> Result<_> {
        let text = SUPPLEMENT
            .replace("[ x ] Service", &format!("{service} Service"))
            .replace("[ ] Purchase", &format!("{reduction} Purchase"));
        let own = read(&text)?;
        Ok((
            own.terms.first().context("no term")?.kind,
            own.to_read.len(),
        ))
    };
    assert_eq!(
        marked("[ ]", "[ X ]")?,
        (Some(OutputKind::PriceReduction), 0)
    );
    assert_eq!(marked("[x]", "[]")?, (Some(OutputKind::Service), 0));
    // The user has to look.
    assert_eq!(marked("[ ]", "[ ]")?, (None, 1));
    assert_eq!(marked("[x]", "[x]")?, (None, 1));
    Ok(())
}

#[test]
fn test_supplement_date_that_does_not_exist() -> Result<()> {
    let own = changed("31.03.2026", "31.09.2026")?;
    let own = once(&own)?;
    assert_eq!(own.due, day(2026, 9, 30));
    assert_eq!(own.date, "31.09.2026");
    assert!(own.is_corrected());
    for text in ["after the fair", "45.03.2026", "31.13.2026"] {
        let own = changed("31.03.2026", text)?;
        assert_eq!((own.from, own.until), (None, None));
        let once = once(&own)?;
        assert_eq!((once.due, once.date.as_str()), (None, text));
        assert_eq!(
            own.terms.first().and_then(|term| term.invoicing),
            Some(Invoicing::OneOff(None))
        );
    }
    Ok(())
}

#[test]
fn test_supplement_quarter_only_if_the_date_ends_one() -> Result<()> {
    for (date, expected) in [
        ("31.03.2026", Some(1)),
        ("30.06.2026", Some(2)),
        ("31.09.2026", Some(3)),
        ("31.12.2026", Some(4)),
        ("31.11.2026", None),
        ("15.03.2026", None),
        ("soon", None::<u8>),
    ] {
        let own = changed("31.03.2026", date)?;
        let expected = expected.map(|quarter| format!("Q{quarter}"));
        assert_eq!(once(&own)?.label(), expected, "{date}");
    }
    Ok(())
}

#[test]
fn test_supplement_amounts() -> Result<()> {
    for (text, amount, currency) in [
        ("GBP 1,250.50", "1250.5", "GBP"),
        ("£ 2,000", "2000", "GBP"),
        ("300 USD", "300", "USD"),
    ] {
        let own = changed("12.500,00 €", text)?;
        let term = own.terms.first().context("no term")?;
        let expected = Offer::Amount(amount.parse()?);
        assert_eq!((&term.offer, term.currency.as_str()), (&expected, currency));
        // The description says another amount.
        assert_eq!(own.to_read.len(), 1, "{:?}", own.to_read);
    }
    Ok(())
}

#[test]
fn test_supplement_says_what_is_missing() -> Result<()> {
    let refused = |from: &str, to: &str| -> Result<_> {
        Ok(read_contracts(&pages(&SUPPLEMENT.replace(from, to))?))
    };
    let missing = |part| vec![Err(ContractError::OtherLayout(part))];
    assert_eq!(
        refused("12.500,00 €", "to be agreed")?,
        missing("Net Invoice Amount")
    );
    assert_eq!(refused("48 Title", "48 Name")?, missing("Title"));
    assert_eq!(
        refused("Shelf budget 2026", "Shelf \u{FFFD}")?,
        [Err(ContractError::Letters)]
    );
    Ok(())
}

#[test]
fn test_supplement_shows_what_the_template_does_not_have() -> Result<()> {
    let own = changed("222 none", "222 Plus 5% for new products")?;
    assert_eq!(
        own.to_read,
        ["Additional comments: Plus 5% for new products"]
    );
    let own = changed(
        "413 | 48 Additional",
        "400 | 48 Cost center | 222 77\n413 | 48 Additional",
    )?;
    assert_eq!(own.to_read, ["Cost center: 77"]);
    Ok(())
}

#[test]
fn test_supplements_stand_next_to_others() -> Result<()> {
    let second = SUPPLEMENT
        .replace("No. 2", "No. 3")
        .replace("31.03.2026", "30.06.2026");
    let numbers = |text: &str| -> Result<Vec<Option<String>>> {
        let found = read_contracts(&pages(text)?);
        let own = |one: Result<Contract, ContractError>| -> Result<_> {
            Ok(one?.supplement.and_then(|own| own.number))
        };
        found.into_iter().map(own).collect()
    };
    let both = [Some("2".to_owned()), Some("3".to_owned())];
    assert_eq!(numbers(&format!("{SUPPLEMENT}\n\n{second}"))?, both);
    assert_eq!(numbers(&format!("{SUPPLEMENT}\n{second}"))?, both);
    let mixed = numbers(&format!("{ENGLISH}\n\n{second}"))?;
    assert_eq!(mixed, [None, Some("3".to_owned())]);
    // A page that has nothing to do with it.
    let note = "0 | 32 Certificate of Completion";
    assert_eq!(numbers(&format!("{SUPPLEMENT}\n\n{note}"))?.len(), 1);
    // A contract can mention them.
    let mention = ENGLISH.replace(
        "652 | 32 Growth",
        "645 | 32 Supplementary agreements need a signature.\n652 | 32 Growth",
    );
    assert_eq!(numbers(&mention)?, [None]);
    Ok(())
}

const HEAD: [&str; 16] = [
    "Condition ID",
    "Supplier (manual)",
    "Description (on JV)",
    "Identifier (for match only)",
    "Currency (manual)",
    "Invoicing",
    "Considered as…",
    "Validity",
    "status of agreement (categorisation)",
    "Condition to be not considered",
    "Levels in € / %",
    "Interpolation",
    "Discount in € / %",
    "Growth level 1",
    "Discount level 1",
    "Condition date (one-off)",
];

/// Rows of Acme: number, name, invoicing, amount and Excel's day.
fn book(rows: &[[&str; 5]]) -> Result<ContractBook> {
    let rows: Vec<Vec<&str>> = rows
        .iter()
        .map(|[id, name, invoicing, amount, day]| {
            vec![
                *id,
                "Acme",
                *name,
                "",
                "EUR",
                *invoicing,
                "Service",
                "only 2026",
                "certain",
                "",
                "in €",
                "no",
                "in €",
                "0",
                *amount,
                *day,
            ]
        })
        .collect();
    let mut lines: Vec<&[&str]> = vec![&HEAD];
    lines.extend(rows.iter().map(Vec::as_slice));
    Ok(read_contract_book(&Cells::new(1, &lines))?)
}

fn check(book: &ContractBook, choices: &ContractChoices) -> Result<ContractCheck> {
    let own = read(SUPPLEMENT)?;
    Ok(compare_contract(&own, "Acme", book, choices))
}

/// 31.03.2026 and 30.06.2026.
const MARCH: &str = "46112";
const JUNE: &str = "46203";

#[test]
fn test_supplement_has_the_row_with_its_date() -> Result<()> {
    let book = book(&[
        ["W-1", "Shelf budget 2026", "one-off", "12500", JUNE],
        ["W-2", "Shelf budget 2026 - Q1", "one-off", "12500", MARCH],
        ["W-3", "Data", "quarterly", "12500", ""],
    ])?;
    let found = check(&book, &ContractChoices::new())?;
    assert_eq!(found.unmentioned, Vec::<usize>::new());
    let own = found.conditions.first().context("no condition")?;
    let Matching::Rows(rows) = &own.matching else {
        anyhow::bail!("{own:?}");
    };
    let rows: Vec<_> = rows.iter().map(|row| (row.row, &row.differences)).collect();
    assert_eq!(rows, [(1, &Vec::new())]);
    Ok(())
}

#[test]
fn test_supplement_does_not_take_another_agreements_row() -> Result<()> {
    for (name, invoicing, amount, day, expected) in [
        (
            "Shelf budget 2026",
            "one-off",
            "12500",
            JUNE,
            Matching::None,
        ),
        ("Shelf budget 2026", "annually", "12500", "", Matching::None),
        ("Data", "one-off", "7", MARCH, Matching::None),
        // Only one of name, amount and date fits.
        (
            "Shelf budget 2026",
            "one-off",
            "7",
            MARCH,
            Matching::Choose(vec![0]),
        ),
        ("Data", "one-off", "12500", MARCH, Matching::Choose(vec![0])),
        (
            "Shelf budget 2026",
            "one-off",
            "12500",
            "",
            Matching::Choose(vec![0]),
        ),
    ] {
        let book = book(&[["W-1", name, invoicing, amount, day]])?;
        let found = check(&book, &ContractChoices::new())?;
        let own = found.conditions.first().context("no condition")?;
        assert_eq!(own.matching, expected, "{name} {invoicing} {amount} {day}");
    }
    Ok(())
}

#[test]
fn test_supplement_compares_the_date_of_a_chosen_row() -> Result<()> {
    let book = book(&[["W-1", "Shelf budget 2026", "one-off", "12500", JUNE]])?;
    let key = |found: &ContractCheck| found.conditions.first().map(|own| own.key.clone());
    let key = key(&check(&book, &ContractChoices::new())?).context("no key")?;
    assert!(key.contains("agreement 2"), "{key}");
    let choices = ContractChoices::from([(key, ["W-1".to_owned()].into())]);
    let found = check(&book, &choices)?;
    let own = found.conditions.first().context("no condition")?;
    let Matching::Rows(rows) = &own.matching else {
        anyhow::bail!("{own:?}");
    };
    let differences = rows.iter().flat_map(|row| &row.differences);
    let differences: Vec<_> = differences
        .map(|one| (one.aspect, one.contract.as_str(), one.workbook.as_str()))
        .collect();
    assert_eq!(differences, [(Aspect::Due, "31.03.2026", "30.06.2026")]);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_supplement_reads_every_date_and_amount(
        year in 2020_u16..2040, month in 1_u8..=12, own in 1_u8..=31, euros in 1_u32..999,
    ) {
        let text = SUPPLEMENT
            .replace("31.03.2026", &format!("{own:02}.{month:02}.{year}"))
            .replace("12.500,00 €", &format!("{euros}.000,00 €"));
        let read = read(&text).map_err(|error| TestCaseError::fail(error.to_string()))?;
        let once = once(&read).map_err(|error| TestCaseError::fail(error.to_string()))?;
        let exists = day(year, month, own).is_some();
        prop_assert_eq!(once.is_corrected(), !exists);
        prop_assert!(once.due.is_some());
        prop_assert!(read.from <= once.due && once.due <= read.until);
        let offer = read.terms.into_iter().next().map(|term| term.offer);
        prop_assert_eq!(offer, Some(Offer::Amount(Decimal::from(euros * 1000))));
    }
}
