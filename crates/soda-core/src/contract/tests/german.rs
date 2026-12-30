//! German agreements, several dates and awards.

use anyhow::{Context, Result};
use proptest::prelude::*;
use rust_decimal::Decimal;

use super::{pages, supplement::SUPPLEMENT};
use crate::{
    calculate::Invoicing,
    calendar::{day, day_text},
    contract::{
        Contract, ContractChoices, Matching, Offer, compare_contract, read_contract_book,
        read_contracts,
    },
    layout::test_support::Cells,
    output::OutputKind,
};

const GERMAN: &str = "\
0 | 17 Docusign Envelope ID: 1
56 | 43 Zusatzvereinbarung Nr. [4]
70 | 43 in Ergänzung zur Jahresvereinbarung vom 01.02.2020, die gültig bleibt.
109 | 43 I. Vertragspartner
136 | 50 Bolt GmbH | 314 Shop AG
178 | 50 - im Folgenden \"Lieferant\" | 314 USt-IdNr. 123
220 | 43 II. Konditionen
246 | 48 Bezeichnung | 239 Promotionbudget 2026
284 | 48 Beschreibung | 239 The supplier pays promotions with a total value of 360.000
296 | 239 EUR for the year 2026.
334 | 48 Abrechnung (bitte ankreuzen) | 239 [ ] Service (per Rechnung)
356 | 352 1)
360 | 239 [ x ] Entgeltminderung | 360 (per Gutschrift)
385 | 48 Abrechnungszeitpunkt | 239 30.06.2026 180.000€
398 | 239 30.09.2026 90.000€
410 | 239 31.12.2026 90.000€
436 | 48 Netto-Rechnungswert | 239 360.000,00 EUR
470 | 43 1)
474 | 52 Falls eine Abrechnung als „Entgeltminderung“ vereinbart wird, folgt eine Meldung
512 | 43 III. Unterschriften
533 | 114 Town
723 | 303 1";

fn read(text: &str) -> Result<Contract> {
    let mut found = read_contracts(&pages(text)?);
    anyhow::ensure!(found.len() == 1, "{found:?}");
    Ok(found.remove(0)?)
}

/// Period, invoice date and offer of each condition.
fn parts(contract: &Contract) -> Vec<String> {
    let text = |day: Option<u32>| day.map_or_else(|| "?".to_owned(), day_text);
    let terms = contract.terms.iter();
    terms
        .filter_map(|term| {
            let own = term.once.as_ref()?;
            let (from, until) = (text(own.from), text(own.until));
            Some(format!("{from}-{until} {} {}", text(own.due), term.offer))
        })
        .collect()
}

#[test]
fn test_german_agreement_has_a_condition_per_date() -> Result<()> {
    let own = read(GERMAN)?;
    assert_eq!(own.supplier.as_deref(), Some("Bolt GmbH"));
    let supplement = own.supplement.as_ref().context("no supplement")?;
    assert_eq!(supplement.number.as_deref(), Some("4"));
    assert_eq!(
        parts(&own),
        [
            "01.01.2026-30.06.2026 30.06.2026 180,000.00",
            "01.07.2026-30.09.2026 30.09.2026 90,000.00",
            "01.10.2026-31.12.2026 31.12.2026 90,000.00",
        ]
    );
    assert_eq!((own.from, own.until), (day(2026, 1, 1), day(2026, 12, 31)));
    for (term, quarter) in own.terms.iter().zip([2, 3, 4]) {
        assert_eq!(term.name, "Promotionbudget 2026");
        assert_eq!(term.currency, "EUR");
        assert_eq!(term.kind, Some(OutputKind::PriceReduction));
        assert_eq!(term.invoicing, Some(Invoicing::OneOff(Some(quarter))));
        assert_eq!(term.limit, None);
    }
    let labels = own
        .terms
        .iter()
        .filter_map(|term| term.once.as_ref()?.label());
    assert_eq!(labels.collect::<Vec<_>>(), ["H1", "Q3", "Q4"]);
    assert_eq!(own.to_read, Vec::<String>::new());
    Ok(())
}

#[test]
fn test_dates_in_one_line_or_with_another_total() -> Result<()> {
    let one_line = GERMAN
        .replace("398 | 239 30.09.2026 90.000€\n", "")
        .replace("410 | 239 31.12.2026 90.000€\n", "")
        .replace(
            "30.06.2026 180.000€",
            "30.06.2026: 180.000€ / 31.12.2026: 180.000 €",
        );
    assert_eq!(parts(&read(&one_line)?).len(), 2);
    let own = read(&GERMAN.replace("31.12.2026 90.000€", "31.12.2026 80.000€"))?;
    assert_eq!(own.terms.len(), 3);
    let note = own.to_read.first().context("no note")?;
    assert!(
        note.contains("350,000.00") && note.contains("360,000.00"),
        "{note}"
    );
    // Nobody knows how much belongs to which date.
    let own = read(&GERMAN.replace("31.12.2026 90.000€", "31.12.2026"))?;
    assert_eq!(own.terms.len(), 1);
    assert!(own.to_read.iter().any(|line| line.contains("31.12.2026")));
    Ok(())
}

#[test]
fn test_amount_that_depends_on_something_has_a_note() -> Result<()> {
    let text = GERMAN
        .replace(
            "The supplier pays promotions with a total value of 360.000",
            "If PV 2026 is 12,5MM€ or higher we get a budget of 360.000",
        )
        .replace("30.06.2026 180.000€", "31.12.2026")
        .replace("398 | 239 30.09.2026 90.000€\n", "")
        .replace("410 | 239 31.12.2026 90.000€\n", "");
    let own = read(&text)?;
    let limit = own.terms.first().and_then(|term| term.limit.as_deref());
    assert!(limit.context("no note")?.contains("12,5MM€"));
    assert_eq!(own.to_read, Vec::<String>::new());
    // Without another figure nothing has to be reached.
    let own = read(&text.replace("is 12,5MM€ or", "is"))?;
    assert_eq!(own.terms.first().and_then(|term| term.limit.clone()), None);
    Ok(())
}

/// A row of Bolt that grants an amount from a level on.
const LEVEL_ROW: [&[&str]; 2] = [
    &[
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
    ],
    &[
        "W-1",
        "Bolt",
        "Promotion budget",
        "",
        "EUR",
        "one-off",
        "Purchase Price Reduction",
        "only 2026",
        "certain",
        "",
        "in €",
        "no",
        "in €",
        "12500000",
        "360000",
        "46387",
    ],
];

#[test]
fn test_amount_from_a_level_on_is_the_agreements_row() -> Result<()> {
    let own = GERMAN
        .replace("30.06.2026 180.000€", "31.12.2026")
        .replace("398 | 239 30.09.2026 90.000€\n", "")
        .replace("410 | 239 31.12.2026 90.000€\n", "");
    let book = read_contract_book(&Cells::new(1, &LEVEL_ROW))?;
    let found = compare_contract(&read(&own)?, "Bolt", &book, &ContractChoices::new());
    let first = found.conditions.first().context("no condition")?;
    let Matching::Rows(rows) = &first.matching else {
        anyhow::bail!("{first:?}");
    };
    let differences = rows.iter().flat_map(|row| &row.differences);
    let differences: Vec<_> = differences
        .map(|own| (own.contract.as_str(), own.workbook.as_str()))
        .collect();
    assert_eq!(
        differences,
        [("360,000.00", "from 12,500,000.00: 360,000.00")]
    );
    Ok(())
}

/// An award without the line that names the supplier and without boxes.
fn award() -> String {
    SUPPLEMENT
        .replace(
            "165 | 49 - in the following \"Supplier\" | 313 VAT 123\n",
            "",
        )
        .replace("Shelf budget 2026", "Innovation Award 2026")
        .replace("[ x ] Service (via invoice)", "Service (via invoice)")
        .replace("333 | 371 1)\n", "")
        .replace(
            "337 | 222 [ ] Purchase Price Reduction | 379 (via credit note by supplier)\n",
            "",
        )
        .replace("31.03.2026", "30.06.2026, to be paid within 14 days.")
        .replace("12.500,00 €", "12500€\n400 | 48 (Participation fee)")
        .replace("222 none", "222 NA\n425 | 303 1")
}

#[test]
fn test_award_is_for_the_month_of_its_date() -> Result<()> {
    let own = read(&award())?;
    assert_eq!(own.supplier.as_deref(), Some("ACME ADVANCED LTD"));
    assert_eq!(parts(&own), ["01.06.2026-30.06.2026 30.06.2026 12,500.00"]);
    let term = own.terms.first().context("no term")?;
    assert_eq!(term.name, "Innovation Award 2026");
    assert_eq!(term.kind, Some(OutputKind::Service));
    assert_eq!(term.offer, Offer::Amount(Decimal::from(12_500)));
    assert_eq!(own.to_read, Vec::<String>::new());
    Ok(())
}

#[test]
fn test_kind_without_boxes() -> Result<()> {
    let kind = |text: &str| -> Result<_> {
        let own = read(&award().replace("Service (via invoice)", text))?;
        Ok(own.terms.first().context("no term")?.kind)
    };
    let reduction = Some(OutputKind::PriceReduction);
    assert_eq!(kind("Purchase Price Reduction")?, reduction);
    assert_eq!(kind("Entgeltminderung (per Gutschrift)")?, reduction);
    assert_eq!(kind("As agreed")?, None);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_periods_of_several_dates_follow_each_other(
        months in proptest::collection::btree_set(1_u8..=12, 2..5), year in 2020_u16..2040,
    ) {
        let dates: Vec<String> = months.iter()
            .map(|month| format!("15.{month:02}.{year} 1.000€")).collect();
        let text = GERMAN
            .replace("398 | 239 30.09.2026 90.000€\n", "")
            .replace("410 | 239 31.12.2026 90.000€\n", "")
            .replace("30.06.2026 180.000€", &dates.join(" / "));
        let own = read(&text).map_err(|error| TestCaseError::fail(format!("{error:#}")))?;
        prop_assert_eq!(own.terms.len(), months.len());
        let mut next = day(year, 1, 1);
        for term in &own.terms {
            let once = term.once.as_ref().ok_or_else(|| TestCaseError::fail("no period"))?;
            prop_assert_eq!(once.from, next);
            prop_assert_eq!(once.until, once.due);
            next = once.until.map(|day| day + 1);
        }
    }
}
