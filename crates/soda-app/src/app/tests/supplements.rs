//! Supplementary agreements in the window.

use soda_core::EntryField;

use super::*;
use crate::{
    contracts::{
        ContractItem, ContractTab,
        files::test_support::{ANNEX, pdf, supplement},
    },
    entries::{EntryStatus, files::test_support::entry_workbook},
};

impl Harness<'_> {
    /// Opens agreements: number, title and invoice date.
    fn agreements(&mut self, own: &[(u8, &str, &str)]) -> Result<()> {
        let rows = [["WKZ-9001", "Marketing", "0.09"]];
        let book = self.dir.file("book.xlsx", &entry_workbook(&rows)?)?;
        let files = own.iter().map(|(number, title, date)| {
            let text = supplement(*number, title, date);
            self.dir.file(&format!("{number}.pdf"), &pdf(&text)?)
        });
        let files = files.collect::<Result<_>>()?;
        self.contract_files(book, files)
    }

    /// What is selected on the contracts page.
    fn selected(&mut self) -> Result<Option<ContractItem>> {
        self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Contracts(page, _) => Ok(page.read(cx).selected()),
            _ => bail!("not on the contracts page"),
        })
    }

    /// Enters the only condition of a file.
    fn enter_agreement(&mut self, file: usize) -> Result<()> {
        self.click(("contracts-tab", 0_usize))?;
        self.click(("contracts-file", file))?;
        self.condition(ContractTab::Open, 0)?;
        self.click("contracts-enter")
    }
}

fn agreements_with_the_same_title_get_two_rows(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("agreements", cx)?;
    app.load_postings()?;
    app.agreements(&[
        (2, "Shelf budget", "31.03.2026"),
        (3, "Shelf budget", "31.09.2026"),
        (4, "Fair budget", "30.06.2026"),
    ])?;
    for file in 0..3 {
        app.enter_agreement(file)?;
    }
    let drafts = app.drafts()?;
    let fields = [
        EntryField::Number,
        EntryField::Description,
        EntryField::Due,
        EntryField::Grants,
    ];
    let found: Vec<_> = drafts
        .iter()
        .map(|(draft, status)| {
            let own = fields.map(|field| draft.get(field).unwrap_or_default());
            (own, *status)
        })
        .collect();
    let expected = [
        ["WKZ-9002", "Shelf budget - Q1", "31.03.2026", "12,500.00"],
        ["WKZ-9004", "Shelf budget - Q3", "30.09.2026", "12,500.00"],
        ["WKZ-9005", "Fair budget", "30.06.2026", "12,500.00"],
    ];
    assert_eq!(found, expected.map(|own| (own, EntryStatus::Unconfirmed)));
    Ok(())
}

/// The text of a field of the first new row.
fn field(app: &mut Harness<'_>, field: EntryField) -> Result<String> {
    let drafts = app.drafts()?;
    let (draft, _) = drafts.first().context("no new row")?;
    Ok(draft.get(field).unwrap_or_default().to_owned())
}

fn the_time_of_an_agreement_changes_with_a_click(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("agreement-time", cx)?;
    app.load_postings()?;
    app.agreements(&[(2, "Shelf budget", "30.06.2026")])?;
    app.enter_agreement(0)?;
    for (button, from) in [
        (0_usize, "01.06.2026"),
        (1, "01.04.2026"),
        (2, "01.01.2026"),
        (0, "01.06.2026"),
        (3, "01.01.2026"),
    ] {
        app.click(("entries-span", button))?;
        assert_eq!(field(&mut app, EntryField::From)?, from, "button {button}");
        assert_eq!(field(&mut app, EntryField::Until)?, "30.06.2026");
    }
    Ok(())
}

fn a_button_leads_back_to_the_contract(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("way-back", cx)?;
    app.load_postings()?;
    let rows = [["WKZ-9001", "Marketing", "0.09"]];
    let book = app.dir.file("book.xlsx", &entry_workbook(&rows)?)?;
    let file = app.dir.file("annex.pdf", &pdf(ANNEX)?)?;
    app.contract_files(book, vec![file])?;
    assert!(!app.shows("contracts-return")?, "it is shown already");
    app.condition(ContractTab::Open, 0)?;
    app.click("contracts-enter")?;
    assert_eq!(field(&mut app, EntryField::Comment)?, "3B");
    assert_eq!(field(&mut app, EntryField::Validity)?, "only 2026");
    assert!(!app.shows(("entries-span", 0_usize))?, "it has no date");
    app.click("contracts-return")?;
    assert_eq!(app.selected()?, Some(ContractItem::Condition(1)));
    app.click("contracts-enter")?;
    assert_eq!(app.drafts()?.len(), 2);
    app.click("contracts-return")?;
    assert_eq!(app.selected()?, None, "each has a row now");
    assert!(!app.shows("contracts-return")?);
    // The first one is found from behind it.
    app.click("contracts-new-rows")?;
    app.click("entries-remove")?;
    app.click("contracts-return")?;
    assert!(app.shows("contracts-enter")?);
    Ok(())
}

fn the_list_shows_invoice_dates(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("agreement-dates", cx)?;
    app.agreements(&[(2, "Shelf budget", "30.06.2026")])?;
    let names = app.cx.update(|cx| match &app.soda.read(cx).screen {
        Screen::Contracts(page, _) => Ok(page.read(cx).names(cx)),
        _ => bail!("not on the contracts page"),
    })?;
    assert_eq!(names, ["Shelf budget · 30 Jun 2026"]);
    Ok(())
}

#[gpui_kit::test]
fn test_the_list_shows_invoice_dates(cx: &mut TestAppContext) {
    check(&the_list_shows_invoice_dates(cx));
}

#[gpui_kit::test]
fn test_the_time_of_an_agreement_changes_with_a_click(cx: &mut TestAppContext) {
    check(&the_time_of_an_agreement_changes_with_a_click(cx));
}

#[gpui_kit::test]
fn test_a_button_leads_back_to_the_contract(cx: &mut TestAppContext) {
    check(&a_button_leads_back_to_the_contract(cx));
}

#[gpui_kit::test]
fn test_agreements_with_the_same_title_get_two_rows(cx: &mut TestAppContext) {
    check(&agreements_with_the_same_title_get_two_rows(cx));
}
