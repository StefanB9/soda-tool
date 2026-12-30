//! Rows that a new contract replaces or does not have, in the window.

use super::*;
use crate::{
    contracts::ContractTab,
    entries::files::test_support::{draft_workbook, entry_workbook, status_workbook},
};

/// The contract has "Marketing" and "Data", but not "Shelf" and "Fair".
const ROWS: [[&str; 3]; 4] = [
    ["WKZ-9001", "Shelf", "0.09"],
    ["WKZ-9002", "Data", "0.03"],
    ["WKZ-9004", "Fair", "0.03"],
    ["WKZ-9005", "Marketing", "0.09"],
];
const DRAFTS: [[&str; 3]; 1] = [["Temp-0001", "Data", "0.02"]];

impl Harness<'_> {
    fn dropped(&mut self) -> Result<Vec<String>> {
        let view = self.new_rows()?;
        Ok(self.cx.update(|cx| {
            let ids = view.read(cx).list(cx).dropped_ids();
            ids.map(str::to_owned).collect()
        }))
    }
}

fn drafts_make_signed_rows_improbable(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("improbable", cx)?;
    app.load_postings()?;
    app.contracts_in(&entry_workbook(&ROWS)?)?;
    app.click("contracts-unsigned")?;
    app.click("contracts-enter-drafts")?;
    assert!(app.shows(("replaced-row", 3_usize))?);
    // This one belongs to another contract.
    app.click(("replaced-row", 2_usize))?;
    app.click("replaced-save")?;
    let status = "status of agreement (categorisation): improbable";
    let expected = ["WKZ-9001", "WKZ-9002", "WKZ-9005"].map(|id| format!("{id} {status}"));
    assert_eq!(app.changes()?, expected);
    assert!(app.shows(("replaced-row", 0_usize))?, "it still counts");
    assert!(!app.shows(("replaced-row", 1_usize))?);
    Ok(())
}

fn a_cancelled_draft_lets_rows_count_again(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("count-again", cx)?;
    app.load_postings()?;
    let rows = [["WKZ-9001", "Shelf", "0.09"], ["WKZ-9002", "Data", "0.03"]];
    app.contracts_in(&draft_workbook(&rows, &DRAFTS)?)?;
    app.click("contracts-new-rows")?;
    app.select_draft(0)?;
    assert!(app.shows("sign-still-counts")?);
    let view = app.new_rows()?;
    app.cx.update(|cx| {
        let store = app.soda.read(cx).store.clone();
        let list = view.read(cx).list(cx);
        list.save_replaced(&["WKZ-9001".to_owned()], "", &mut store.borrow_mut())
    })?;
    app.click("contracts-back")?;
    // Somebody made the other one improbable by hand.
    let rows = rows.map(|[id, name, share]| [id, name, share, "improbable"]);
    app.contracts_in(&status_workbook(&rows, &DRAFTS)?)?;
    app.click("contracts-new-rows")?;
    assert_eq!(app.changes()?, [""; 0], "it is done");
    app.select_draft(0)?;
    assert!(!app.shows("sign-still-counts")?);
    app.click("sign-cancelled")?;
    let again = |id: &str| format!("{id} status of agreement (categorisation): certain");
    assert_eq!(app.changes()?, [again("WKZ-9001")]);
    app.click(("improbable-counts", 0_usize))?;
    assert_eq!(app.changes()?, [again("WKZ-9001"), again("WKZ-9002")]);
    assert!(!app.shows(("improbable-counts", 0_usize))?);
    app.click("sign-take-back")?;
    assert_eq!(app.changes()?, [again("WKZ-9002")]);
    Ok(())
}

fn a_signed_draft_leads_to_dropped_rows(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("dropped-by-draft", cx)?;
    app.load_postings()?;
    let rows = ROWS.map(|[id, name, share]| [id, name, share, "improbable"]);
    app.contracts_in(&status_workbook(&rows, &DRAFTS)?)?;
    app.click("contracts-new-rows")?;
    app.select_draft(0)?;
    assert!(!app.shows("dropped-save")?, "it is not signed yet");
    app.click("sign-confirm")?;
    assert!(app.shows(("dropped-delete", 1_usize))?);
    assert!(
        !app.shows(("dropped-delete", 2_usize))?,
        "Marketing goes on"
    );
    app.click("dropped-save")?;
    assert_eq!(app.dropped()?, ["WKZ-9004"]);
    let changes = app.changes()?;
    assert_eq!(
        changes.last().map(String::as_str),
        Some("WKZ-9001 Comment consideration: Cancel, Old"),
        "it was invoiced"
    );
    assert!(!app.shows("dropped-save")?);
    Ok(())
}

fn a_signed_contract_leads_to_dropped_rows(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("dropped-by-contract", cx)?;
    app.contracts_in(&entry_workbook(&ROWS)?)?;
    app.condition(ContractTab::Unmentioned, 0)?;
    app.click("contracts-settle")?;
    assert!(app.shows("dropped-no-postings")?);
    app.click("dropped-save")?;
    assert_eq!(app.lines()?, 0, "nothing is suggested");
    app.click(("dropped-delete", 0_usize))?;
    app.click(("dropped-cancel", 1_usize))?;
    app.click(("dropped-stays", 1_usize))?;
    app.click("dropped-save")?;
    assert_eq!(app.dropped()?, ["WKZ-9001"]);
    assert_eq!(app.lines()?, 1);
    let view = app.new_rows()?;
    app.cx.update_window(app.window, |_, window, cx| {
        view.update(cx, |view, cx| {
            view.show(crate::entries::EntryItem::Dropped(0), window, cx);
        });
    })?;
    app.cx.run_until_parked();
    app.click("entries-remove")?;
    assert_eq!(app.dropped()?, [""; 0]);
    Ok(())
}

#[gpui_kit::test]
fn test_drafts_make_signed_rows_improbable(cx: &mut TestAppContext) {
    check(&drafts_make_signed_rows_improbable(cx));
}

#[gpui_kit::test]
fn test_a_cancelled_draft_lets_rows_count_again(cx: &mut TestAppContext) {
    check(&a_cancelled_draft_lets_rows_count_again(cx));
}

#[gpui_kit::test]
fn test_a_signed_draft_leads_to_dropped_rows(cx: &mut TestAppContext) {
    check(&a_signed_draft_leads_to_dropped_rows(cx));
}

#[gpui_kit::test]
fn test_a_signed_contract_leads_to_dropped_rows(cx: &mut TestAppContext) {
    check(&a_signed_contract_leads_to_dropped_rows(cx));
}
