//! Values in tables with several columns.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use proptest::prelude::*;

use super::{pages, percent, read_contract};
use crate::{
    Invoicing, Level, OutputKind, Unit,
    contract::{ColumnChoices, Contract, Offer},
};

/// A contract whose columns have two currencies.
const REGIONS: &str = "\
0 | 32 This renewal relates to the Annual Agreement signed with Acme on 14.03.2020
10 | 32 Conditions I (on-invoice discounts)
20 | 32 Range | 405 UK | 518 EU
30 | 32 Base (Price list) | 400 2026 | 513 2026
40 | 32 Currency | 402 GBP | 515 EUR
50 | 32 Conditions III (off-invoice discounts)
60 | 32 Bonus Agreement¹⁾ | 271 < 1,100,000. GBP | 398 0.00%
70 | 32 Calculated on: | 264 >= 1,100,000. GBP | 398 0.70%
80 | 32 Total Purchasing Volume Running Year
90 | 32 Payment at Year End | 270 < 900,000. EUR | 511 0.00%
100 | 264 >= 900,000. EUR | 511 0.70%
110 | 32 Expected Bonus Level³⁾ | 264 >= 1,100,000. GBP | 398 0.70%
120 | 264 >= 900,000. EUR | 511 0.70%
130 | 32 Promotion¹⁾ | 254 Payment at Year End | 455 4.00%
140 | 32 Online Fair²⁾ | 254 Payment at Year End | 507 60,000
150 | 32 Campaign²⁾ | 254 Payment at Year End | 397 7,000
160 | 32 Expected Autoshipment³⁾ | 398 0.30% | 511 0.40%
170 | 32 Net III = Net Total | 396 90.00% | 508 90.00%
180 | 32 Footnotes
190 | 32 1) Considered as purchase price reduction. The supplier issues a credit note.
200 | 32 2) Considered as service. We issue an invoice.
210 | 32 3) Non-binding basis for calculation of discount rates.
220 | 32 Term of the Agreement
230 | 32 Valid from 01.01.2026 until 31.12.2026.";

fn read(text: &str) -> Result<Contract> {
    Ok(read_contract(&pages(text)?)?)
}

/// Name, range, currency and offer of each condition.
fn short(contract: &Contract) -> Vec<String> {
    let terms = contract.terms.iter();
    terms
        .map(|term| {
            let range = term.range.as_deref().unwrap_or("-");
            format!(
                "{} | {range} | {} | {}",
                term.name, term.currency, term.offer
            )
        })
        .collect()
}

/// A table with these columns and one line of values.
fn table(columns: &[&str], currencies: &[&str], value: (u32, &str)) -> Result<Contract> {
    let cells = |texts: &[&str]| -> String {
        let texts = (1..).zip(texts);
        let cells = texts.map(|(place, text)| format!("{} {text}", 200 + 100 * place));
        cells.collect::<Vec<_>>().join(" | ")
    };
    let (left, text) = value;
    read(&format!(
        "0 | 32 Conditions I (on-invoice discounts)\n10 | 32 Range | {}\n20 | 32 Base (Price \
         list){}\n30 | 32 Currency | {}\n40 | 32 Conditions III (off-invoice discounts)\n50 | 32 \
         Promotion | {left} {text}\n60 | 32 Net III = Net Total\n70 | 32 Footnotes",
        cells(columns),
        cells(&vec!["2026"; columns.len()]),
        cells(currencies),
    ))
}

#[test]
fn test_columns_with_two_currencies_have_conditions_of_their_own() -> Result<()> {
    let contract = read(REGIONS)?;
    assert_eq!(
        short(&contract),
        [
            "Bonus Agreement | UK | GBP | from 1,100,000.00: 0.7%",
            "Bonus Agreement | EU | EUR | from 900,000.00: 0.7%",
            "Promotion | UK | GBP | 4%",
            "Promotion | EU | EUR | 4%",
            "Online Fair | EU | EUR | 60,000.00",
            "Campaign | UK | GBP | 7,000.00",
        ]
    );
    let bonuses = contract.terms.iter().take(2);
    for bonus in bonuses {
        assert_eq!(bonus.invoicing, Some(Invoicing::Annually));
        assert_eq!(bonus.kind, Some(OutputKind::PriceReduction));
    }
    assert!(contract.terms.iter().all(|term| !term.columns.unsure));
    assert_eq!(contract.to_read, Vec::<String>::new());
    Ok(())
}

#[test]
fn test_levels_that_start_again_in_a_column_are_another_bonus() -> Result<()> {
    let again = "100 | 264 >= 900,000. EUR | 511 0.70%
102 | 32 Payment at Year End | 270 < 500 EUR | 511 0.00%
104 | 264 >= 500 EUR | 511 0.10%";
    let contract = read(&REGIONS.replace("100 | 264 >= 900,000. EUR | 511 0.70%", again))?;
    let first = contract.terms.get(..3).context("too few")?;
    let names: Vec<_> = first.iter().map(|term| term.name.as_str()).collect();
    assert_eq!(names, ["Bonus Agreement"; 3]);
    let last = first.last().map(|term| &term.offer);
    let expected = Offer::Levels {
        levels_in: Unit::Amount,
        levels: vec![Level {
            from: 500.into(),
            discount: percent("0.1")?,
        }],
    };
    assert_eq!(last, Some(&expected));
    Ok(())
}

#[test]
fn test_single_value_counts_for_the_columns_it_is_printed_at() -> Result<()> {
    let (three, euros) = (["Dry", "Wet", "Snacks"], ["EUR"; 3]);
    let read = |left| -> Result<(Vec<String>, bool)> {
        let contract = table(&three, &euros, (left, "4.00%"))?;
        let unsure = contract.terms.iter().any(|term| term.columns.unsure);
        Ok((short(&contract), unsure))
    };
    let own = |range: &str| (vec![format!("Promotion | {range} | EUR | 4%")], false);
    assert_eq!(read(296)?, own("Dry"));
    assert_eq!(read(496)?, own("Snacks"));
    assert_eq!(read(346)?, own("-"), "between two columns");
    let (middle, unsure) = read(396)?;
    assert_eq!(middle, own("-").0);
    assert!(unsure, "it can also be for the middle column only");
    // Two columns have none in the middle.
    let contract = table(&["UK", "EU"], &["EUR"; 2], (346, "4.00%"))?;
    assert_eq!(short(&contract), own("-").0);
    // The same amount in two currencies is unlikely.
    let contract = table(&["UK", "EU"], &["GBP", "EUR"], (346, "4,000"))?;
    assert_eq!(contract.terms.len(), 2);
    assert!(contract.terms.iter().all(|term| term.columns.unsure));
    Ok(())
}

fn chosen(contract: &Contract, term: usize, columns: &[&str]) -> Result<Contract> {
    let key = contract.terms.get(term).context("no term")?;
    let columns: BTreeSet<String> = columns.iter().map(ToString::to_string).collect();
    let choices = ColumnChoices::from([(key.columns.key.clone(), columns)]);
    Ok(contract.with_columns(&choices))
}

#[test]
fn test_chosen_columns_replace_those_of_the_app() -> Result<()> {
    let contract = read(REGIONS)?;
    assert_eq!(contract.columns(), ["UK", "EU"]);
    let changed = chosen(&contract, 2, &["EU"])?;
    assert_eq!(changed.terms.len(), 5);
    assert_eq!(short(&changed)[2], "Promotion | EU | EUR | 4%");
    let changed = chosen(&contract, 4, &["UK", "EU"])?;
    assert_eq!(
        short(&changed)[4..6],
        [
            "Online Fair | UK | GBP | 60,000.00",
            "Online Fair | EU | EUR | 60,000.00"
        ]
    );
    // The user has decided.
    let unsure = table(&["Dry", "Wet", "Snacks"], &["EUR"; 3], (396, "4.00%"))?;
    let changed = chosen(&unsure, 0, &["Dry", "Snacks"])?;
    assert_eq!(
        short(&changed),
        [
            "Promotion | Dry | EUR | 4%",
            "Promotion | Snacks | EUR | 4%"
        ]
    );
    assert!(changed.terms.iter().all(|term| !term.columns.unsure));
    // Neither nothing nor a column of another contract is an answer.
    for columns in [&[][..], &["Garden"]] {
        assert_eq!(chosen(&contract, 2, columns)?, contract);
    }
    Ok(())
}

#[test]
fn test_columns_with_the_same_name_can_be_told_apart() -> Result<()> {
    let contract = table(
        &["All", "Dry", "Dry"],
        &["EUR", "EUR", "GBP"],
        (296, "4.00%"),
    )?;
    assert_eq!(contract.columns(), ["All", "Dry", "Dry (2)"]);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_chosen_columns_are_exactly_those_of_the_conditions(
        gbp in proptest::collection::vec(any::<bool>(), 2..6),
        picks in proptest::collection::vec(any::<bool>(), 6),
    ) {
        let names: Vec<String> = (0..gbp.len()).map(|place| format!("P{place}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let currencies: Vec<&str> = gbp.iter().map(|gbp| if *gbp { "GBP" } else { "EUR" }).collect();
        let contract = table(&names, &currencies, (296, "4.00%"));
        let contract = contract.map_err(|error| TestCaseError::fail(error.to_string()))?;
        let picked: Vec<&str> = names.iter().zip(&picks).filter(|(_, pick)| **pick)
            .map(|(name, _)| *name).collect();
        prop_assume!(!picked.is_empty());
        let changed = chosen(&contract, 0, &picked)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let own: BTreeSet<&str> = picked.iter().copied().collect();
        for term in &changed.terms {
            let columns: BTreeSet<&str> = term.columns.labels.iter().map(String::as_str).collect();
            prop_assert_eq!(&columns, &own);
        }
        // Every currency of the chosen columns has a condition, and no other.
        let wanted: BTreeSet<&str> = names.iter().zip(&currencies)
            .filter(|(name, _)| own.contains(*name)).map(|(_, currency)| *currency).collect();
        let found: BTreeSet<&str> = changed.terms.iter()
            .map(|term| term.currency.as_str()).collect();
        prop_assert_eq!(found, wanted);
    }
}
