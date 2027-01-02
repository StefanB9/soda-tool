//! Entering new conditions in the window.

use soda_core::{EntryDraft, EntryField};
use soda_excel::{CellRef, StoredValue, Workbook};

use super::*;
use crate::{
    contracts::ContractTab,
    entries::{EntryItem, EntryStatus, files::test_support::entry_workbook, tests::postings},
    entries_page::EntriesView,
};

const ROWS: [[&str; 3]; 2] = [
    ["WKZ-9001", "Marketing", "0.09"],
    ["WKZ-9002", "Data", "0.03"],
];

impl Harness<'_> {
    pub(super) fn new_rows(&mut self) -> Result<Entity<EntriesView>> {
        self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Contracts(page, _) => Ok(page.read(cx).entries().clone()),
            Screen::Tickets(page, _) => page.read(cx).entries().cloned().context("no list"),
            _ => bail!("not on the contracts page"),
        })
    }

    pub(super) fn load_postings(&mut self) -> Result<()> {
        let postings = postings()?;
        self.cx.update(|cx| {
            let store = self.soda.read(cx).store.clone();
            store.borrow_mut().save_sap(&postings)
        })
    }

    /// The new conditions with their status.
    pub(super) fn drafts(&mut self) -> Result<Vec<(EntryDraft, EntryStatus)>> {
        let view = self.new_rows()?;
        Ok(self.cx.update(|cx| {
            let list = view.read(cx).list(cx);
            let entries = list.items().into_iter().filter_map(|item| match item {
                EntryItem::Entry(id) => list.entry(id),
                _ => None,
            });
            entries
                .map(|entry| (entry.draft.clone(), list.status(entry)))
                .collect()
        }))
    }

    fn draft(&mut self) -> Result<(EntryDraft, EntryStatus)> {
        self.drafts()?.into_iter().next().context("no new row")
    }

    pub(super) fn lines(&mut self) -> Result<usize> {
        let view = self.new_rows()?;
        Ok(self.cx.update(|cx| view.read(cx).list(cx).items().len()))
    }

    /// Selects the condition at `place` of a list.
    pub(super) fn condition(&mut self, tab: ContractTab, place: usize) -> Result<()> {
        let tab = ContractTab::ALL.iter().position(|own| *own == tab);
        self.click(("contracts-tab", tab.context("no tab")?))?;
        self.select_contract_line(place)
    }
}

fn new_rows_get_into_a_file(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("new-rows", cx)?;
    app.load_postings()?;
    app.contracts_in(&entry_workbook(&ROWS)?)?;
    // The promotion has no row, and the data another share.
    app.condition(ContractTab::Open, 0)?;
    app.click("contracts-enter")?;
    let (draft, status) = app.draft()?;
    assert_eq!(status, EntryStatus::Unconfirmed, "{draft:?}");
    assert_eq!(draft.get(EntryField::Number), Some("WKZ-9004"));
    assert_eq!(
        draft.get(EntryField::Kind),
        Some("Purchase Price Reduction")
    );
    app.click("entries-confirm")?;
    assert_eq!(app.draft()?.1, EntryStatus::Ready);
    app.condition(ContractTab::Open, 0)?;
    assert!(!app.shows("contracts-enter")?, "it is on the list");
    app.condition(ContractTab::Open, 1)?;
    app.click(("contracts-change", 1_usize))?;
    assert!(!app.shows(("contracts-change", 1_usize))?);
    app.click("contracts-new-rows")?;
    assert_eq!(app.lines()?, 2);

    app.click("entries-write")?;
    let folder = app.dir.file("x", b"")?;
    let folder = folder.parent().context("no folder")?.to_owned();
    let answer = folder.clone();
    app.cx.simulate_path_prompt_response(|_| Some(vec![answer]));
    app.cx.run_until_parked();
    assert!(app.shows("entries-written")?);
    assert_eq!(app.draft()?.1, EntryStatus::Written);
    let file = std::fs::read(folder.join("New_conditions_2026_2026-09-04.xlsx"))?;
    let file = Workbook::open(file)?;
    let value = |sheet: &str, row, column| -> Result<Option<StoredValue>> {
        let cells = file.cells(sheet)?;
        let cell = cells.get(CellRef::new(row, column)?);
        Ok(cell.and_then(|cell| cell.value.clone()))
    };
    let text = |text: &str| Some(StoredValue::Text(text.to_owned()));
    assert_eq!(value("New rows", 2, 2)?, text("WKZ-9004"));
    assert_eq!(value("Changes", 2, 6)?, text("WKZ-9002"));

    // The user has pasted it into the workbook.
    app.click("contracts-back")?;
    let mut rows = ROWS.to_vec();
    rows.push(["WKZ-9004", "Promotion", "0.02"]);
    rows[1][2] = "0.01";
    app.contracts_in(&entry_workbook(&rows)?)?;
    assert_eq!(app.lines()?, 1, "the cell is changed");
    assert_eq!(
        app.draft()?.1,
        EntryStatus::Differs,
        "it is a service there"
    );
    app.click("contracts-new-rows")?;
    let view = app.new_rows()?;
    app.cx.update_window(app.window, |_, window, cx| {
        view.update(cx, |view, cx| {
            let item = view.list(cx).items().first().copied();
            view.show(item.context("no line")?, window, cx);
            anyhow::Ok(())
        })
    })??;
    assert!(app.shows("entries-differences")?);
    app.click("entries-accept")?;
    assert_eq!(app.draft()?.1, EntryStatus::InWorkbook);
    assert!(!app.shows("entries-differences")?);
    app.click("entries-remove")?;
    assert_eq!(app.lines()?, 0);
    assert!(app.shows("entries-empty")?);
    Ok(())
}

fn new_rows_need_no_contract(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("no-contract", cx)?;
    let book = app.dir.file("book.xlsx", &entry_workbook(&ROWS)?)?;
    app.choose("open-workbook", book)?;
    app.click("open-entries")?;
    assert!(app.shows("entries-numbers")?, "SAP was never loaded");
    app.click("entries-add")?;
    assert!(!app.shows("entries-suggest")?);
    assert!(!app.shows(EntryField::Due.code())?, "only for one-offs");
    let before = app.draft()?;
    app.click(EntryField::Description.code())?;
    app.type_text("Shelf")?;
    app.click(EntryField::Number.code())?;
    app.type_text("WKZ-9001")?;
    let (draft, _) = app.draft()?;
    assert_ne!(draft, before.0);
    assert_eq!(draft.get(EntryField::Description), Some("Shelf"));
    assert_eq!(draft.get(EntryField::Number), Some("WKZ-9001"));
    // The rest of the supplier's fields comes with its name.
    let view = app.new_rows()?;
    app.cx.update_window(app.window, |_, window, cx| {
        view.update(cx, |view, cx| {
            let own = |field, text: &str| (field, text.to_owned());
            view.choose(&[own(EntryField::Supplier, "Acme")], window, cx);
            view.choose(&[own(EntryField::Invoicing, "one-off")], window, cx);
        });
    })?;
    app.cx.run_until_parked();
    let (draft, _) = app.draft()?;
    assert_eq!(draft.get(EntryField::Contractor), Some("Shop AG"));
    assert_eq!(draft.get(EntryField::SapNumber), Some("77"));
    assert!(app.shows(EntryField::Due.code())?);
    app.click("contracts-back")?;
    assert!(app.shows("open-entries")?);
    Ok(())
}

fn new_rows_replace_a_row_with_another_name(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("replace-row", cx)?;
    app.load_postings()?;
    app.contracts_in(&entry_workbook(&ROWS)?)?;
    app.condition(ContractTab::Open, 1)?;
    app.click(("contracts-replace", 1_usize))?;
    let (draft, _) = app.draft()?;
    assert_eq!(draft.get(EntryField::Replaces), Some("WKZ-9002"));
    app.click("entries-suggest")?;
    assert_eq!(app.draft()?.0.get(EntryField::Number), Some("WKZ-9004"));
    app.condition(ContractTab::Open, 1)?;
    assert!(!app.shows(("contracts-replace", 1_usize))?);
    Ok(())
}

/// The contract's second condition is "Data"; the row has another name.
fn a_new_condition_keeps_a_number_without_invoices(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("keep-number", cx)?;
    app.load_postings()?;
    let mut rows = ROWS;
    rows[1][1] = "Data and more";
    app.contracts_in(&entry_workbook(&rows)?)?;
    app.condition(ContractTab::Open, 1)?;
    app.click(("contracts-keep-number", 1_usize))?;
    let (draft, status) = app.draft()?;
    assert_eq!(draft.get(EntryField::Number), Some("WKZ-9002"));
    assert_eq!(draft.get(EntryField::Description), Some("Data"));
    assert_ne!(status, EntryStatus::InWorkbook);
    app.condition(ContractTab::Open, 1)?;
    assert!(
        !app.shows(("contracts-keep-number", 1_usize))?,
        "it is on the list"
    );
    // The user can still take a new number; then nothing is overwritten.
    app.click("contracts-new-rows")?;
    let view = app.new_rows()?;
    let item = app.cx.update(|cx| view.read(cx).list(cx).items()[0]);
    app.cx.update_window(app.window, |_, window, cx| {
        view.update(cx, |view, cx| view.show(item, window, cx));
    })?;
    app.cx.run_until_parked();
    app.click("entries-suggest")?;
    let (draft, _) = app.draft()?;
    assert_eq!(draft.get(EntryField::Number), Some("WKZ-9004"));
    assert_eq!(draft.get(EntryField::Replaces), None);
    Ok(())
}

fn an_invoiced_number_is_not_offered_for_another_name(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("invoiced-number", cx)?;
    app.load_postings()?;
    let rows = [
        ["WKZ-9002", "Marketing", "0.09"],
        ["WKZ-9001", "Data and more", "0.03"],
    ];
    app.contracts_in(&entry_workbook(&rows)?)?;
    app.condition(ContractTab::Open, 1)?;
    assert!(app.shows(("contracts-replace", 1_usize))?);
    assert!(!app.shows(("contracts-keep-number", 1_usize))?);
    Ok(())
}

fn a_typed_number_of_a_row_is_confirmed(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("typed-number", cx)?;
    app.load_postings()?;
    let book = app.dir.file("book.xlsx", &entry_workbook(&ROWS)?)?;
    app.choose("open-workbook", book)?;
    app.click("open-entries")?;
    app.click("entries-add")?;
    let view = app.new_rows()?;
    app.cx.update_window(app.window, |_, window, cx| {
        view.update(cx, |view, cx| {
            for (field, text) in [
                (EntryField::Supplier, "Acme"),
                (EntryField::Description, "Shelf"),
                (EntryField::Grants, "2%"),
                (EntryField::Invoicing, "quarterly"),
                (EntryField::Kind, "Service"),
                (EntryField::Validity, "permanent"),
                (EntryField::ContractYear, "2026"),
                (EntryField::From, "01.01.2026"),
                (EntryField::Until, "31.12.2026"),
                (EntryField::Source, ""),
                (EntryField::Number, ""),
            ] {
                view.choose(&[(field, text.to_owned())], window, cx);
            }
        });
    })?;
    app.cx.run_until_parked();
    app.click(EntryField::Number.code())?;
    app.type_text("WKZ-9002")?;
    assert_eq!(app.draft()?.1, EntryStatus::Unconfirmed, "it is allowed");
    app.click("entries-confirm")?;
    let (draft, status) = app.draft()?;
    assert_eq!(status, EntryStatus::Ready);
    assert_eq!(draft.get(EntryField::Replaces), Some("WKZ-9002"));
    Ok(())
}

fn a_new_row_when_no_similar_one_is_right(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("none-of-these", cx)?;
    app.load_postings()?;
    let mut rows = ROWS;
    // Only with the same discount are they alike.
    rows[1] = ["WKZ-9002", "Marketing", "0.09"];
    app.contracts_in(&entry_workbook(&rows)?)?;
    app.condition(ContractTab::Open, 0)?;
    assert!(app.shows(("contracts-choose", 1_usize))?);
    assert!(
        !app.shows("contracts-enter-all")?,
        "they have no row at all"
    );
    app.click("contracts-enter")?;
    assert_eq!(
        app.draft()?.0.get(EntryField::Description),
        Some("Marketing")
    );
    app.condition(ContractTab::Open, 0)?;
    assert!(!app.shows("contracts-enter")?, "it is on the list");
    // The two without a row are entered together.
    app.condition(ContractTab::Open, 1)?;
    app.click("contracts-enter-all")?;
    let numbers = app.drafts()?;
    let numbers: Vec<_> = numbers
        .iter()
        .map(|(draft, _)| draft.get(EntryField::Number))
        .collect();
    assert_eq!(numbers, ["WKZ-9004", "WKZ-9005", "WKZ-9006"].map(Some));
    Ok(())
}

fn a_workbook_without_the_columns_still_shows_contracts(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("no-entry-columns", cx)?;
    let book = crate::contracts::files::test_support::contract_book(&ROWS)?;
    app.contracts_in(&book)?;
    app.condition(ContractTab::Open, 0)?;
    assert!(!app.shows("contracts-enter")?);
    app.click("contracts-new-rows")?;
    assert!(app.shows("entries-problem")?);
    Ok(())
}

#[gpui_kit::test]
fn test_new_rows_get_into_a_file(cx: &mut TestAppContext) {
    check(&new_rows_get_into_a_file(cx));
}

#[gpui_kit::test]
fn test_new_rows_need_no_contract(cx: &mut TestAppContext) {
    check(&new_rows_need_no_contract(cx));
}

#[gpui_kit::test]
fn test_new_rows_replace_a_row_with_another_name(cx: &mut TestAppContext) {
    check(&new_rows_replace_a_row_with_another_name(cx));
}

#[gpui_kit::test]
fn test_a_new_condition_keeps_a_number_without_invoices(cx: &mut TestAppContext) {
    check(&a_new_condition_keeps_a_number_without_invoices(cx));
}

#[gpui_kit::test]
fn test_an_invoiced_number_is_not_offered_for_another_name(cx: &mut TestAppContext) {
    check(&an_invoiced_number_is_not_offered_for_another_name(cx));
}

#[gpui_kit::test]
fn test_a_typed_number_of_a_row_is_confirmed(cx: &mut TestAppContext) {
    check(&a_typed_number_of_a_row_is_confirmed(cx));
}

#[gpui_kit::test]
fn test_a_new_row_when_no_similar_one_is_right(cx: &mut TestAppContext) {
    check(&a_new_row_when_no_similar_one_is_right(cx));
}

#[gpui_kit::test]
fn test_a_workbook_without_the_columns_still_shows_contracts(cx: &mut TestAppContext) {
    check(&a_workbook_without_the_columns_still_shows_contracts(cx));
}
