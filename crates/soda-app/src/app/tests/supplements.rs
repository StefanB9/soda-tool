//! Supplementary agreements in the window.

use soda_core::EntryField;

use super::*;
use crate::{
    contracts::{
        ContractTab,
        files::test_support::{pdf, supplement},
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

#[gpui_kit::test]
fn test_agreements_with_the_same_title_get_two_rows(cx: &mut TestAppContext) {
    check(&agreements_with_the_same_title_get_two_rows(cx));
}
