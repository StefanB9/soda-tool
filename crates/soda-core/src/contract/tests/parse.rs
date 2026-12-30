use anyhow::{Context, Result};
use proptest::prelude::*;

use super::{ENGLISH, GERMAN, pages, percent, read_contract};
use crate::{
    Invoicing, Level, OutputKind, Unit,
    contract::{Contract, ContractError, ContractTerm, Offer, values},
    date,
};

fn read(text: &str) -> Result<Contract> {
    Ok(read_contract(&pages(text)?)?)
}

/// Name, range and offer of each condition.
fn short(contract: &Contract) -> Vec<(&str, Option<&str>, &Offer)> {
    let terms = contract.terms.iter();
    terms
        .map(|term| (term.name.as_str(), term.range.as_deref(), &term.offer))
        .collect()
}

fn levels(levels: &[(i64, &str)]) -> Result<Offer> {
    let levels = levels.iter().map(|(from, discount)| {
        Ok(Level {
            from: percent(&from.to_string())?,
            discount: percent(discount)?,
        })
    });
    Ok(Offer::Levels {
        levels_in: Unit::Percent,
        discount_in: Unit::Percent,
        levels: levels.collect::<Result<_>>()?,
    })
}

#[test]
fn test_contract_reads_the_english_template() -> Result<()> {
    let contract = read(ENGLISH)?;
    assert_eq!(contract.supplier.as_deref(), Some("Acme on Sea"));
    assert_eq!(contract.from.and_then(date), Some((2025, 1, 1)));
    assert_eq!(contract.until.and_then(date), Some((2025, 12, 31)));
    assert!(contract.extended);
    let expected = [
        ("Bonus Agreement", Some("Dry 30L"), levels(&[(10, "3.4")])?),
        (
            "Bonus Agreement",
            Some("Wet, small 8L"),
            levels(&[(10, "0.3"), (20, "0.6"), (30, "2.7")])?,
        ),
        ("Promo Rabatt", None, Offer::Share(percent("3.1")?)),
        ("Marketing Rabatt", None, Offer::Share(percent("9")?)),
        (
            "Marketing Rabatt",
            Some("Wet, small 8L"),
            Offer::Share(percent("8")?),
        ),
        ("Autoshipment Discount", None, Offer::Share(percent("4")?)),
        ("Shop Consultant", None, Offer::Amount(80_000.into())),
    ];
    let expected: Vec<_> = expected
        .iter()
        .map(|(name, range, offer)| (*name, *range, offer))
        .collect();
    assert_eq!(short(&contract), expected);
    assert!(contract.terms.iter().all(|term| term.currency == "EUR"));
    Ok(())
}

#[test]
fn test_contract_reads_footnotes_and_payment() -> Result<()> {
    let contract = read(ENGLISH)?;
    let find = |name: &str| -> Result<&ContractTerm> {
        let found = contract.terms.iter().find(|term| term.name == name);
        found.with_context(|| format!("no {name}"))
    };
    let bonus = find("Bonus Agreement")?;
    assert_eq!(bonus.kind, Some(OutputKind::PriceReduction));
    assert_eq!(bonus.invoicing, Some(Invoicing::Annually));
    assert!(bonus.interpolated && !bonus.own_period);
    let words = bonus.words.join("\n");
    assert!(
        words.contains(">= 10 %") && words.contains("Payment at Year End"),
        "{words}"
    );
    let marketing = find("Marketing Rabatt")?;
    assert_eq!(marketing.kind, Some(OutputKind::Service));
    assert_eq!(marketing.invoicing, Some(Invoicing::Quarterly));
    assert!(!marketing.interpolated);
    let auto = find("Autoshipment Discount")?;
    assert!(auto.words.join(" ").contains("Total Sales Price"));
    assert_eq!(find("Promo Rabatt")?.invoicing, Some(Invoicing::BiAnnually));
    assert!(find("Shop Consultant")?.own_period);
    Ok(())
}

#[test]
fn test_contract_lists_sentences_with_figures() -> Result<()> {
    let contract = read(ENGLISH)?;
    assert_eq!(
        contract.to_read,
        ["Growth bonus - For small packs a bonus of 3,4% is agreed, if purchases grow."]
    );
    Ok(())
}

#[test]
fn test_contract_reads_the_german_template() -> Result<()> {
    let contract = read(GERMAN)?;
    assert_eq!(contract.supplier.as_deref(), Some("Bolt GmbH"));
    assert_eq!(contract.until.and_then(date), Some((2026, 12, 31)));
    assert!(!contract.extended);
    let expected = [
        ("Werbung", None, &Offer::Share(percent("2.15")?)),
        ("Budget", None, &Offer::Amount(1_250_000.into())),
    ];
    assert_eq!(short(&contract), expected);
    let kinds: Vec<_> = contract.terms.iter().map(|term| term.kind).collect();
    assert_eq!(
        kinds,
        [Some(OutputKind::Service), Some(OutputKind::PriceReduction)]
    );
    Ok(())
}

#[test]
fn test_contract_says_why_it_cannot_be_read() -> Result<()> {
    let error = |text: &str| -> Result<ContractError> {
        read_contract(&pages(text)?).err().context("it was read")
    };
    // The electronic signature stamps scanned pages too.
    let scan = "0 | 17 Docusign Envelope ID: 1\n\n0 | 17 Certificate Of Completion";
    assert_eq!(error(scan)?, ContractError::Pictures);
    assert_eq!(error("")?, ContractError::NoText);
    let other = "0 | 32 Our own contract\n9 | 32 You get 5% of everything we sell";
    assert!(matches!(error(other)?, ContractError::OtherLayout(_)));
    let damaged = ENGLISH.replace("9.00%", "\u{FFFD}.00%");
    assert_eq!(error(&damaged)?, ContractError::Letters);
    Ok(())
}

#[test]
fn test_contract_keeps_unknown_values_for_the_user() -> Result<()> {
    let contract = read(&ENGLISH.replace("80,000", "to be agreed"))?;
    assert!(
        !contract
            .terms
            .iter()
            .any(|term| term.name == "Shop Consultant")
    );
    assert!(
        contract
            .to_read
            .iter()
            .any(|line| line.contains("to be agreed"))
    );
    // Without a readable footnote nobody knows who writes the invoice.
    let contract = read(&ENGLISH.replace("Marketing Rabatt²⁾", "Marketing Rabatt"))?;
    let marketing = contract
        .terms
        .iter()
        .find(|term| term.name == "Marketing Rabatt");
    assert_eq!(marketing.context("lost")?.kind, None);
    Ok(())
}

#[test]
fn test_contract_error_display() {
    assert_eq!(
        ContractError::NoText.to_string(),
        "the pages are only pictures, such as a scan, so the text cannot be read"
    );
    assert_eq!(
        ContractError::Pictures.to_string(),
        "no conditions were found, and some pages are only pictures, such as a scan"
    );
    assert_eq!(
        ContractError::OtherLayout("Currency").to_string(),
        "this is not the usual template: \"Currency\" is missing"
    );
    assert_eq!(
        ContractError::Letters.to_string(),
        "some letters of the conditions cannot be read"
    );
}

#[test]
fn test_values_reads_numbers_of_both_languages() -> Result<()> {
    for (text, expected) in [
        ("80,000", "80000"),
        ("80.000", "80000"),
        ("1.250.000,50", "1250000.50"),
        ("1,250,000.50", "1250000.50"),
        ("80000", "80000"),
        ("99,5", "99.5"),
        ("€ 2,500", "2500"),
        ("2.500 EUR", "2500"),
    ] {
        assert_eq!(values::amount(text), Some(expected.parse()?), "{text}");
    }
    for text in ["", "2025 or later", "1.2.3", "Net 1", "1,25,0"] {
        assert_eq!(values::amount(text), None, "{text}");
    }
    assert_eq!(values::share("2,15%"), Some(percent("2.15")?));
    assert_eq!(values::share("9.00 %"), Some(percent("9")?));
    assert_eq!(values::share("12.00"), None);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_values_reads_every_written_amount(cents in 0_i64..100_000_000_000, german: bool) {
        let amount = rust_decimal::Decimal::new(cents, 2);
        let mut text = crate::amount_text(amount);
        if german {
            text = text.replace(',', "_").replace('.', ",").replace('_', ".");
        }
        prop_assert_eq!(values::amount(&text), Some(amount));
    }
}
