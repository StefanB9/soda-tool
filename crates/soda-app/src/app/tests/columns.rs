//! Contracts with several columns, and conditions of another kind.

use super::*;
use crate::{
    contracts::{ContractTab, files::test_support::pdf},
    entries::files::test_support::{draft_workbook, entry_workbook},
};

/// A contract with a column for each of two currencies.
const REGIONS: &str = "\
0 | 32 This renewal relates to the Annual Agreement signed with Acme Ltd. on 14.03.2020
20 | 32 Conditions I (on-invoice discounts)
30 | 32 Range | 405 UK | 518 EU
40 | 32 Base (Price list) | 400 2026 | 513 2026
50 | 32 Currency | 402 GBP | 515 EUR
60 | 32 Conditions III (off-invoice discounts)
70 | 32 Online Fair\u{b2} | 215 Quarterly payment | 511 60,000
80 | 32 Net III = Net Total | 396 84.00% | 508 84.00%
90 | 32 Footnotes
100 | 32 1) Considered as purchase price reduction. The supplier issues a credit note.
110 | 32 2) Considered as service. We issue an invoice.
120 | 32 III. Term of the Agreement
130 | 32 Valid from 01.01.2026 until 31.12.2026. It shall automatically be extended.";

impl Harness<'_> {
    fn regions(&mut self) -> Result<()> {
        let rows = [["WKZ-9001", "Marketing", "0.09"]];
        let book = self.dir.file("regions.xlsx", &entry_workbook(&rows)?)?;
        let contract = self.dir.file("regions.pdf", &pdf(REGIONS)?)?;
        self.contract_files(book, vec![contract])
    }

    /// The range and currency of the contract's conditions.
    fn ranges(&mut self) -> Result<Vec<String>> {
        self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Contracts(page, _) => Ok(page.read(cx).ranges(cx)),
            _ => bail!("not on the contracts page"),
        })
    }
}

fn the_user_chooses_columns(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("columns", cx)?;
    app.load_postings()?;
    app.regions()?;
    assert_eq!(app.ranges()?, ["EU EUR"]);
    app.condition(ContractTab::Open, 0)?;
    assert!(!app.shows("contracts-columns-again")?);
    app.click(("contracts-column", 1_usize))?;
    assert_eq!(app.ranges()?, ["EU EUR"], "it has to be for something");
    app.click(("contracts-column", 0_usize))?;
    assert_eq!(app.ranges()?, ["UK GBP", "EU EUR"]);
    assert!(app.shows("contracts-words")?, "it is still selected");
    app.click(("contracts-column", 1_usize))?;
    assert_eq!(app.ranges()?, ["UK GBP"]);
    app.click("contracts-enter")?;
    let drafts = app.drafts()?;
    let currency = drafts.first().and_then(|(draft, _)| {
        let currency = draft.get(soda_core::EntryField::Currency);
        currency.map(str::to_owned)
    });
    assert_eq!(currency.as_deref(), Some("GBP"));
    app.click("contracts-back")?;
    app.regions()?;
    assert_eq!(app.ranges()?, ["UK GBP"], "it is remembered");
    app.condition(ContractTab::Open, 0)?;
    app.click("contracts-columns-again")?;
    assert_eq!(app.ranges()?, ["EU EUR"]);
    assert!(!app.shows("contracts-columns-again")?);
    Ok(())
}

/// The contract says that the promotion is a price reduction.
const SERVICE: [[&str; 3]; 1] = [["WKZ-9001", "Promotion", "0.02"]];

fn an_invoiced_condition_gets_another_kind(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("other-kind", cx)?;
    app.contracts_in(&entry_workbook(&SERVICE)?)?;
    let find = |app: &mut Harness<'_>| -> Result<()> {
        // The first and the last one have no row.
        app.condition(ContractTab::Open, 1)
    };
    find(&mut app)?;
    assert!(app.shows("contracts-kind-problem")?, "was it invoiced?");
    app.click(("contracts-change", 0_usize))?;
    assert_eq!(app.changes()?, [""; 0]);
    app.click("contracts-back")?;
    app.load_postings()?;
    app.contracts_in(&entry_workbook(&SERVICE)?)?;
    find(&mut app)?;
    assert!(!app.shows("contracts-kind-problem")?);
    app.click(("contracts-change", 0_usize))?;
    assert_eq!(
        app.changes()?,
        [
            "WKZ-9001 Considered as…: Purchase Price Reduction",
            "WKZ-9001 Comment: Cancel Service",
        ]
    );
    Ok(())
}

fn a_signed_draft_gets_another_kind(cx: &mut TestAppContext) -> Result<()> {
    let drafts = [["Temp-0001", "Promotion", "0.02"]];
    let sign = |app: &mut Harness<'_>| -> Result<()> {
        app.contracts_in(&draft_workbook(&SERVICE, &drafts)?)?;
        app.click("contracts-new-rows")?;
        app.select_draft(0)?;
        app.click("sign-confirm")
    };
    let mut app = Harness::new("signed-kind", cx)?;
    sign(&mut app)?;
    assert_eq!(app.changes()?, [""; 0], "was it invoiced?");
    app.click("contracts-back")?;
    app.load_postings()?;
    sign(&mut app)?;
    let changes = app.changes()?;
    let note = "WKZ-9001 Comment: Cancel Service";
    let id = "Temp-0001 Comment: Cancel Service";
    assert!(
        changes.iter().any(|one| one == note || one == id),
        "{changes:?}"
    );
    Ok(())
}

#[gpui_kit::test]
fn test_the_user_chooses_columns(cx: &mut TestAppContext) {
    check(&the_user_chooses_columns(cx));
}

#[gpui_kit::test]
fn test_an_invoiced_condition_gets_another_kind(cx: &mut TestAppContext) {
    check(&an_invoiced_condition_gets_another_kind(cx));
}

#[gpui_kit::test]
fn test_a_signed_draft_gets_another_kind(cx: &mut TestAppContext) {
    check(&a_signed_draft_gets_another_kind(cx));
}
