//! Contracts of suppliers without conditions in the window.

use soda_core::EntryField;

use super::*;
use crate::{
    contracts::ContractTab, contracts_page::ContractsPage,
    entries::files::test_support::supplier_workbook,
};

impl Harness<'_> {
    /// The fields of the first new row that a supplier decides about.
    fn supplier_fields(&mut self) -> Result<[String; 4]> {
        let drafts = self.drafts()?;
        let (draft, _) = drafts.first().context("no new row")?;
        Ok([
            EntryField::Supplier,
            EntryField::Organisation,
            EntryField::Contractor,
            EntryField::SapNumber,
        ]
        .map(|field| draft.get(field).unwrap_or_default().to_owned()))
    }

    fn contracts_page(&mut self) -> Result<Entity<ContractsPage>> {
        self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Contracts(page, _) => Ok(page.clone()),
            _ => bail!("not on the contracts page"),
        })
    }

    /// Writes another name for the new supplier.
    fn name_supplier(&mut self, name: &str) -> Result<()> {
        let page = self.contracts_page()?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| page.write_new_name(name, window, cx));
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    fn contract_supplier(&mut self) -> Result<Option<String>> {
        let page = self.contracts_page()?;
        Ok(self.cx.update(|cx| page.read(cx).supplier_name(cx)))
    }
}

fn known_suppliers_can_be_entered(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("known-supplier", cx)?;
    app.load_postings()?;
    let suppliers = [["Acme", "9100", "Shop AG", "shop"]];
    app.contracts_in(&supplier_workbook(&suppliers)?)?;
    assert!(app.shows("contracts-confirm")?, "suggested by its name");
    assert!(app.shows("contracts-no-rows")?);
    assert!(!app.shows("contracts-nothing")?);
    app.click("contracts-confirm")?;
    app.condition(ContractTab::Open, 0)?;
    app.click("contracts-enter")?;
    assert_eq!(app.supplier_fields()?, ["Acme", "shop", "Shop AG", "9100"]);
    Ok(())
}

fn unknown_suppliers_get_a_name(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("unknown-supplier", cx)?;
    app.load_postings()?;
    let book = supplier_workbook(&[["Dune", "9100", "Shop AG", "shop"]])?;
    app.contracts_in(&book)?;
    assert!(app.shows("contracts-nothing")?, "a supplier is needed");
    app.click("contracts-new-supplier")?;
    assert!(app.shows("contracts-new-name")?);
    assert!(!app.shows("contracts-like")?, "no name is like it");
    app.click("contracts-new-cancel")?;
    assert!(!app.shows("contracts-new-name")?);
    app.click("contracts-new-supplier")?;
    app.click("contracts-new-use")?;
    assert!(!app.shows("contracts-new-name")?);
    assert!(app.shows("contracts-no-rows")?);
    app.condition(ContractTab::Open, 0)?;
    app.click("contracts-enter")?;
    assert_eq!(app.supplier_fields()?, ["Acme Ltd.", "", "", ""]);
    let drafts = app.drafts()?;
    let (draft, _) = drafts.first().context("no new row")?;
    assert_eq!(draft.get(EntryField::Number), Some("WKZ-0001"));
    app.click("contracts-back")?;
    app.contracts_in(&book)?;
    assert!(!app.shows("contracts-nothing")?, "the name is remembered");
    Ok(())
}

fn new_names_are_compared_with_the_known_ones(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("spelled-supplier", cx)?;
    let suppliers = [
        ["Acme East", "9100", "Shop AG", "shop"],
        ["Acme West", "9101", "Shop AG", "shop"],
    ];
    app.contracts_in(&supplier_workbook(&suppliers)?)?;
    app.click("contracts-new-supplier")?;
    app.name_supplier("acme")?;
    assert!(app.shows("contracts-like")?, "two are similar");
    app.name_supplier(" ")?;
    app.click("contracts-new-use")?;
    assert!(app.shows("contracts-new-name")?, "a name is needed");
    app.name_supplier("ACME WEST")?;
    app.click("contracts-new-use")?;
    assert_eq!(app.contract_supplier()?.as_deref(), Some("Acme West"));
    Ok(())
}

#[gpui_kit::test]
fn test_known_suppliers_can_be_entered(cx: &mut TestAppContext) {
    check(&known_suppliers_can_be_entered(cx));
}

#[gpui_kit::test]
fn test_unknown_suppliers_get_a_name(cx: &mut TestAppContext) {
    check(&unknown_suppliers_get_a_name(cx));
}

#[gpui_kit::test]
fn test_new_names_are_compared_with_the_known_ones(cx: &mut TestAppContext) {
    check(&new_names_are_compared_with_the_known_ones(cx));
}
