//! Agreements whose conditions are in an annex.

use anyhow::{Context, Result};
use proptest::prelude::*;

use super::{pages, percent};
use crate::{
    calculate::Invoicing,
    calendar::day,
    contract::{Contract, ContractError, Offer, read_contracts},
    output::OutputKind,
};

/// The first page of an agreement that leaves the rest to its annex.
const TITLE: &str = "\
0 | 43 Supplementary Agreement No.3B
14 | 43 to the existing Annual Agreement dated 01.02.2020 that remain valid.
53 | 43 I. Parties to the Agreement
80 | 50 Acme Ltd | 314 Shop AG
122 | 50 - in the following \"Supplier\" | 314 VAT 123
167 | 43 II. Terms and conditions
193 | 48 Title | 223 Additional Support 2026
218 | 48 Description | 223 Discounts related to the period 01.01.2026
231 | 223 – 31.12.2026: Acme North & Acme South
256 | 48 Invoice Date | 223 See Annex 1
281 | 48 Net Invoice Amount | 223 See Annex 1
307 | 48 Additional comments
371 | 43 III. Signatures
396 | 43 Place | 326 Town
667 | 303 1";

/// Values in the middle of a row's lines.
const LIST: &str = "\
0 | 43 Annex 1 – Additional Terms and Conditions (off-invoice
21 | 43 discounts)
73 | 177 Net Invoice | 332 Invoice Legal
81 | 84 Condition | 243 Base Reference | 407 Payment Details | 507 Invoicing
88 | 184 Amount | 348 Entity
114 | 48 Additional Marketing | 407 Quarterly
122 | 174 8,00% | 241 PV Net I | 325 Acme North | 491 Service
130 | 48 Discount– Acme North | 407 Invoicing
156 | 48 Shelf Fee | 407 Quarterly | 491 Purchase Price
163 | 174 60.000 € | 241 PV Net I | 325 Acme North
171 | 407 Invoicing | 491 Reduction
197 | 48 Shelf Fee | 407 Quarterly
205 | 174 90.000 € | 241 PV Net I | 325 Acme South | 491 Service
212 | 407 Invoicing
667 | 303 2";

/// Values in the first line of a row.
const HIGH_LIST: &str = "\
0 | 43 Annex 1 – Additional Terms and Conditions
73 | 84 Condition | 176 Net Invoice | 242 Base Reference | 331 Invoice Legal | 423 Payment | 507 \
                         Invoicing
88 | 184 Amount | 347 Entity | 428 Details
114 | 48 Shelf Fee | 174 60.000 € | 241 PV Net I | 325 Acme North | 407 Quarterly | 491 Service
130 | 407 Invoicing
156 | 48 Meta | 174 300.000 € | 241 PV Net I | 325 Acme North | 407 Quarterly | 491 Service
167 | 94 1)
171 | 48 Campaign | 407 Invoicing
220 | 43 1) The shop receives €210.5K from its client for this,
233 | 43 which is no annual agreement.
667 | 303 2";

/// A table with footnotes above the names and bonuses in blocks.
const TABLE: &str = "\
0 | 43 Annex 1 –Terms and Conditions Acme North
85 | 44 Conditions I (on-invoice discounts)
95 | 343 Dry | 433 Wet | 523 Garden
121 | 340 (North Price | 430 (North Price | 520 (North Price
124 | 44 Base (Price list)
127 | 348 list ) 2025 | 438 list ) 2025 | 528 list ) 2025
136 | 44 Currency | 345 EUR | 435 EUR | 525 EUR
239 | 44 Conditions III (off-invoice discounts)
246 | 44 Calculation Base: | 206 PV previous year | 335 paid on Net I | 425 paid on Net I | 515 \
                     paid on Net I
260 | 111 1)3)
262 | 44 Bonus Agreement
270 | 44 Calculated on: | 226 +20% Growth of wet food | 434 2,00%
277 | 44 Net sales Value
285 | 160 Quarterly Invoicing
291 | 77 1)
293 | 44 Share Bonus
301 | 44 Calculated on:
308 | 44 Growth over the market
316 | 160 Quarterly Invoicing | 434 0,60%
330 | 82 3)
331 | 44 Expected Bonus | 434 2,60%
345 | 123 2)
347 | 44 Promotions Discount | 215 Quarterly payment | 434 3,50%
356 | 44 Reports ²⁾ | 215 Quarterly payment | 434 4,10%
375 | 123 2)
378 | 44 Segments | 215 Quarterly payment | 344 1,30% | 434 1,30% | 524 0,00%
424 | 44 Net III = Net Total | 344 80,10% | 434 60,20% | 524 80,10%
432 | 44 Footnotes
438 | 44 1)
441 | 48 Considered as purchase price reduction. The supplier issues a credit note.
446 | 44 2)
449 | 48 Considered as service. We issue an invoice.
456 | 44 3)
459 | 48 Non-binding basis for calculation of discount rates.";

fn read(annex: &[&str]) -> Result<Vec<Contract>> {
    let text = format!("{TITLE}\n\n{}", annex.join("\n\n"));
    let found = read_contracts(&pages(&text)?).into_iter();
    Ok(found.collect::<Result<_, _>>()?)
}

fn one(annex: &str) -> Result<Contract> {
    let mut found = read(&[annex])?;
    anyhow::ensure!(found.len() == 1, "{found:?}");
    Ok(found.remove(0))
}

/// Name, range, offer and currency of each condition.
fn short(contract: &Contract) -> Vec<String> {
    let terms = contract.terms.iter();
    terms
        .map(|term| {
            let range = term.range.as_deref().unwrap_or("-");
            let (name, currency) = (&term.name, &term.currency);
            format!("{name} | {range} | {} | {currency}", term.offer)
        })
        .collect()
}

#[test]
fn test_annex_list_has_a_condition_per_row() -> Result<()> {
    let own = one(LIST)?;
    assert_eq!(own.supplier.as_deref(), Some("Acme Ltd"));
    assert_eq!((own.from, own.until), (day(2026, 1, 1), day(2026, 12, 31)));
    assert!(!own.extended);
    let supplement = own.supplement.as_ref().context("no supplement")?;
    assert_eq!(supplement.number.as_deref(), Some("3B"));
    assert_eq!(
        short(&own),
        [
            "Additional Marketing Discount - Acme North | - | 8% | EUR",
            "Shelf Fee | Acme North | 60,000.00 | EUR",
            "Shelf Fee | Acme South | 90,000.00 | EUR",
        ]
    );
    let kinds: Vec<_> = own.terms.iter().filter_map(|term| term.kind).collect();
    let (service, reduction) = (OutputKind::Service, OutputKind::PriceReduction);
    assert_eq!(kinds, [service, reduction, service]);
    for term in &own.terms {
        assert_eq!(term.invoicing, Some(Invoicing::Quarterly));
        assert!(term.once.is_none());
        assert!(term.words.iter().any(|line| line.contains("PV Net I")));
    }
    assert_eq!(own.to_read, Vec::<String>::new());
    Ok(())
}

#[test]
fn test_annex_list_with_values_in_the_first_line() -> Result<()> {
    let own = one(HIGH_LIST)?;
    assert_eq!(
        short(&own),
        [
            "Shelf Fee | - | 60,000.00 | EUR",
            "Meta Campaign | - | 300,000.00 | EUR",
        ],
        "a single company tells nothing apart"
    );
    assert_eq!(
        own.to_read,
        ["1) The shop receives €210.5K from its client for this, which is no annual agreement."]
    );
    Ok(())
}

#[test]
fn test_annex_list_keeps_what_it_cannot_read() -> Result<()> {
    let own = one(&LIST.replace("8,00%", "to be agreed"))?;
    assert_eq!(own.terms.len(), 2, "{:?}", own.terms);
    assert!(own.to_read.iter().any(|line| line.contains("to be agreed")));
    // A second page without the headings.
    let more = "0 | 48 Another Fee | 174 5.000 € | 491 Service";
    let found = read(&[LIST, more])?;
    let notes = found.first().map(|own| own.to_read.as_slice());
    let notes = notes.context("no contract")?;
    assert!(
        notes.iter().any(|line| line.contains("Page 3")),
        "{notes:?}"
    );
    Ok(())
}

#[test]
fn test_annex_table_reads_blocks_and_notes_above_names() -> Result<()> {
    let own = one(TABLE)?;
    assert_eq!(own.supplier.as_deref(), Some("Acme Ltd"));
    assert_eq!((own.from, own.until), (day(2026, 1, 1), day(2026, 12, 31)));
    assert_eq!(own.columns(), ["Dry", "Wet", "Garden"]);
    assert_eq!(
        short(&own),
        [
            "Bonus Agreement | - | 2% | EUR",
            "Share Bonus | - | 0.6% | EUR",
            "Promotions Discount | - | 3.5% | EUR",
            "Reports | - | 4.1% | EUR",
            "Segments | Dry, Wet | 1.3% | EUR",
        ]
    );
    let kinds: Vec<_> = own.terms.iter().filter_map(|term| term.kind).collect();
    let (service, reduction) = (OutputKind::Service, OutputKind::PriceReduction);
    assert_eq!(kinds, [reduction, reduction, service, service, service]);
    let quarterly = Some(Invoicing::Quarterly);
    assert!(own.terms.iter().all(|term| term.invoicing == quarterly));
    let limits: Vec<_> = own.terms.iter().map(|term| term.limit.as_deref()).collect();
    let bonus = Some("+20% Growth of wet food");
    assert_eq!(limits, [bonus, None, None, None, None]);
    assert_eq!(own.to_read, Vec::<String>::new());
    Ok(())
}

#[test]
fn test_annex_block_can_have_levels() -> Result<()> {
    let levels = "270 | 44 Calculated on: | 226 >= 10 % | 434 2,00%
273 | 226 >= 20 % | 434 3,00%";
    let own = one(&TABLE.replace(
        "270 | 44 Calculated on: | 226 +20% Growth of wet food | 434 2,00%",
        levels,
    ))?;
    assert_eq!(
        short(&own).first().map(String::as_str),
        Some("Bonus Agreement | - | from 10%: 2%, from 20%: 3% | EUR")
    );
    assert_eq!(own.terms.first().and_then(|term| term.limit.clone()), None);
    Ok(())
}

#[test]
fn test_annex_can_have_several_tables() -> Result<()> {
    let found = read(&[TABLE, TABLE, "0 | 25 Certificate"])?;
    let parts: Vec<_> = found
        .iter()
        .map(|own| (own.part, own.supplement.is_some(), own.terms.len()))
        .collect();
    assert_eq!(parts, [(1, true, 5), (2, true, 5)]);
    Ok(())
}

#[test]
fn test_annex_that_is_missing_or_different() -> Result<()> {
    let error = |text: &str| -> Result<_> { Ok(read_contracts(&pages(text)?)) };
    let missing = [Err(ContractError::OtherLayout("Annex"))];
    assert_eq!(error(TITLE)?, missing);
    let other = format!("{TITLE}\n\n0 | 43 Annex 1\n10 | 43 We talk about it.");
    assert_eq!(error(&other)?, missing);
    let damaged = LIST.replace("Shelf Fee", "Shelf \u{FFFD}");
    let damaged = error(&format!("{TITLE}\n\n{damaged}"))?;
    assert_eq!(damaged, [Err(ContractError::Letters)]);
    Ok(())
}

#[test]
fn test_annex_belongs_to_the_agreement_before_it() -> Result<()> {
    let second = TITLE.replace("No.3B", "No.3C");
    let text = format!("{TITLE}\n\n{LIST}\n\n{second}\n\n{HIGH_LIST}");
    let found = read_contracts(&pages(&text)?);
    let found: Vec<Contract> = found.into_iter().collect::<Result<_, _>>()?;
    let own: Vec<_> = found
        .iter()
        .map(|own| {
            let number = own
                .supplement
                .as_ref()
                .and_then(|own| own.number.as_deref());
            (number, own.terms.len())
        })
        .collect();
    assert_eq!(own, [(Some("3B"), 3), (Some("3C"), 2)]);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// Every row has between one and four lines, and its value in any of
    /// them.
    #[test]
    fn test_annex_list_reads_every_row(
        rows in proptest::collection::vec((1_u32..5, 0_u32..4, 1_u32..999), 1..12),
    ) {
        let mut text = LIST.lines().take(5).collect::<Vec<_>>().join("\n");
        let mut top = 110;
        for (index, (lines, value, amount)) in rows.iter().enumerate() {
            for line in 0..*lines {
                let name = format!("{top} | 48 Part{line} of{index}");
                let value = (line == value % lines).then(|| format!(" | 174 {amount}.000 €"));
                text = format!("{text}\n{name}{}", value.unwrap_or_default());
                top += 8;
            }
            top += 18;
        }
        let own = one(&text).map_err(|error| TestCaseError::fail(format!("{error:#}")))?;
        prop_assert_eq!(own.terms.len(), rows.len());
        for (term, (index, (lines, _, amount))) in own.terms.iter().zip(rows.iter().enumerate()) {
            prop_assert_eq!(&term.offer, &Offer::Amount((amount * 1000).into()));
            let name: Vec<String> = (0..*lines).map(|line| format!("Part{line} of{index}")).collect();
            prop_assert_eq!(&term.name, &name.join(" "));
        }
    }
}

#[test]
fn test_annex_shares_are_exact() -> Result<()> {
    let own = one(LIST)?;
    let first = own.terms.first().context("no term")?;
    assert_eq!(first.offer, Offer::Share(percent("8")?));
    Ok(())
}
