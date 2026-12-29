//! Drafts of contracts and signing them in the window.

use soda_core::{EntryField, SignedDraft, Signing};
use soda_excel::Workbook;

use super::*;
use crate::{
    contracts::ContractTab,
    entries::{
        EntryItem,
        files::test_support::{draft_workbook, entry_workbook},
    },
};

const ROWS: [[&str; 3]; 2] = [
    ["WKZ-9001", "Marketing", "0.09"],
    ["WKZ-9002", "Data", "0.03"],
];
const DRAFTS: [[&str; 3]; 2] = [
    ["Temp-0001", "Data", "0.02"],
    ["Temp-0002", "Promotion", "0.02"],
];

impl Harness<'_> {
    fn signed(&mut self) -> Result<Vec<SignedDraft>> {
        let view = self.new_rows()?;
        Ok(self
            .cx
            .update(|cx| view.read(cx).list(cx).signed().to_vec()))
    }

    fn changes(&mut self) -> Result<Vec<String>> {
        let view = self.new_rows()?;
        Ok(self.cx.update(|cx| {
            let changes = view.read(cx).list(cx).changes().into_iter();
            changes
                .map(|change| format!("{} {}: {}", change.id, change.header, change.new))
                .collect()
        }))
    }

    /// Says which row the draft shown replaces.
    fn replace_by_draft(&mut self, id: &str) -> Result<()> {
        let view = self.new_rows()?;
        self.cx.update_window(self.window, |_, window, cx| {
            view.update(cx, |view, cx| view.set_replaced(id, window, cx));
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    fn select_draft(&mut self, index: usize) -> Result<()> {
        let view = self.new_rows()?;
        self.cx.update_window(self.window, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.show(EntryItem::Draft(index), window, cx);
            });
        })?;
        self.cx.run_until_parked();
        Ok(())
    }
}

fn an_unsigned_contract_gives_drafts(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("unsigned-contract", cx)?;
    app.load_postings()?;
    app.contracts_in(&entry_workbook(&ROWS)?)?;
    assert!(!app.shows("contracts-enter-drafts")?, "it is signed");
    app.click("contracts-unsigned")?;
    app.condition(ContractTab::Open, 1)?;
    assert!(
        !app.shows(("contracts-change", 1_usize))?,
        "the signed row stays"
    );
    app.click(("contracts-enter-draft", 1_usize))?;
    app.click(("contracts-tab", 0_usize))?;
    app.click("contracts-enter-drafts")?;
    let drafts = app.drafts()?;
    let drafts: Vec<_> = drafts
        .iter()
        .map(|(draft, _)| {
            [
                EntryField::Number,
                EntryField::Description,
                EntryField::Signed,
            ]
            .map(|field| draft.get(field).unwrap_or_default().to_owned())
        })
        .collect();
    let expected = [
        ["Temp-0001", "Data", "no"],
        ["Temp-0002", "Marketing", "no"],
        ["Temp-0003", "Promotion", "no"],
    ];
    assert_eq!(drafts, expected.map(|own| own.map(str::to_owned)));
    app.click(("contracts-tab", 0_usize))?;
    assert!(!app.shows("contracts-enter-drafts")?, "all are entered");
    app.click("contracts-back")?;
    app.contracts_in(&entry_workbook(&ROWS)?)?;
    app.condition(ContractTab::Open, 1)?;
    assert!(!app.shows(("contracts-change", 1_usize))?, "remembered");
    app.click("contracts-signed")?;
    app.condition(ContractTab::Open, 1)?;
    assert!(app.shows(("contracts-change", 1_usize))?);
    Ok(())
}

fn signed_drafts_take_the_place_of_signed_rows(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("signed-drafts", cx)?;
    app.load_postings()?;
    app.contracts_in(&draft_workbook(&ROWS, &DRAFTS)?)?;
    app.click("contracts-new-rows")?;
    assert_eq!(app.lines()?, 0, "drafts are only offered");
    app.click("entries-drafts")?;
    app.select_draft(0)?;
    // The contract says 1% where the draft says 2%.
    assert!(app.shows("sign-differs")?);
    assert!(app.shows(("sign-keep", 0_usize))?);
    assert!(!app.shows("sign-number")?, "the number stays");
    assert!(app.shows("sign-deletes")?);
    assert!(
        app.shows(("sign-cancel", 0_usize))?,
        "Marketing has no draft"
    );
    app.click("sign-confirm")?;
    let kept = SignedDraft {
        draft: "Temp-0001".to_owned(),
        signing: Signing::Keeps("WKZ-9002".to_owned()),
    };
    assert_eq!(app.signed()?, std::slice::from_ref(&kept));
    assert_eq!(app.changes()?, ["WKZ-9002 Discount level 1: 1%"]);
    // The supplier's next draft follows; no row has its name.
    assert!(app.shows("sign-number")?);
    assert!(!app.shows(("sign-keep", 0_usize))?);
    assert!(!app.shows("sign-deletes")?, "its row stays");
    app.click("sign-confirm")?;
    assert!(app.shows("sign-take-back")?);
    let changes = app.changes()?;
    assert!(
        changes.contains(&"Temp-0002 Condition ID: WKZ-9004".to_owned()),
        "{changes:?}"
    );

    app.click("entries-list")?;
    app.click("entries-write")?;
    let folder = app.dir.file("x", b"")?;
    let folder = folder.parent().context("no folder")?.to_owned();
    let answer = folder.clone();
    app.cx.simulate_path_prompt_response(|_| Some(vec![answer]));
    app.cx.run_until_parked();
    assert!(app.shows("entries-written")?);
    let file = std::fs::read(folder.join("New_conditions_2026-09-04.xlsx"))?;
    let cells = Workbook::open(file)?;
    let cells = cells.cells("Changes")?;
    let last = u32::try_from(changes.len())? + 2;
    let what = cells.get(soda_excel::CellRef::new(last, 1)?);
    let what = what.and_then(|cell| cell.value.clone());
    let delete = soda_excel::StoredValue::Text("Delete the row".to_owned());
    assert_eq!(what, Some(delete));

    app.select_draft(0)?;
    app.click("sign-take-back")?;
    assert_eq!(app.signed()?.len(), 1);
    assert!(app.shows(("sign-keep", 0_usize))?, "it is asked again");
    app.click(("sign-cancel", 0_usize))?;
    assert!(!app.shows(("sign-cancel", 0_usize))?);
    assert_eq!(
        app.changes()?.last().map(String::as_str),
        Some("WKZ-9001 Comment consideration: Cancel, Old")
    );

    // The user has done it.
    app.click("contracts-back")?;
    let rows = [
        ["WKZ-9001", "Marketing", "0.09"],
        ["WKZ-9002", "Data", "0.01"],
        ["WKZ-9004", "Promotion", "0.02"],
    ];
    app.contracts_in(&entry_workbook(&rows)?)?;
    assert_eq!(app.signed()?, []);
    app.click("contracts-new-rows")?;
    app.click("entries-drafts")?;
    assert!(app.shows("entries-empty")?);
    Ok(())
}

fn a_draft_keeps_the_number_of_a_row_without_invoices(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("draft-keeps-number", cx)?;
    app.load_postings()?;
    app.contracts_in(&draft_workbook(&ROWS, &DRAFTS)?)?;
    app.click("contracts-new-rows")?;
    app.click("entries-drafts")?;
    app.select_draft(1)?;
    assert!(!app.shows("sign-keep-replaced")?, "none is replaced");
    app.replace_by_draft("WKZ-9001")?;
    assert!(!app.shows("sign-keep-replaced")?, "it is invoiced");
    app.replace_by_draft("WKZ-9002")?;
    app.click("sign-keep-replaced")?;
    assert!(app.shows("sign-deletes")?);
    app.click("sign-confirm")?;
    let kept = SignedDraft {
        draft: "Temp-0002".to_owned(),
        signing: Signing::Keeps("WKZ-9002".to_owned()),
    };
    assert_eq!(app.signed()?, [kept]);
    let changes = app.changes()?;
    assert!(
        changes.contains(&"WKZ-9002 Description (on JV): Promotion".to_owned()),
        "{changes:?}"
    );
    Ok(())
}

fn a_draft_leads_from_the_signed_contract_to_signing(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("draft-in-contract", cx)?;
    // Without postings no number is suggested.
    let rows = [["WKZ-9001", "Marketing", "0.09"]];
    app.contracts_in(&draft_workbook(&rows, &DRAFTS)?)?;
    app.condition(ContractTab::Open, 0)?;
    let row = (0..3).find(|row: &usize| {
        app.shows(("contracts-now-signed", *row))
            .unwrap_or_default()
    });
    app.click(("contracts-now-signed", row.context("no draft")?))?;
    assert!(app.shows("sign-new")?);
    app.click("sign-confirm")?;
    assert_eq!(app.signed()?, [], "the number is missing");
    app.click("sign-number")?;
    app.type_text("WKZ-9008")?;
    app.click("sign-confirm")?;
    assert_eq!(app.signed()?.len(), 1);
    Ok(())
}

#[gpui_kit::test]
fn test_an_unsigned_contract_gives_drafts(cx: &mut TestAppContext) {
    check(&an_unsigned_contract_gives_drafts(cx));
}

#[gpui_kit::test]
fn test_signed_drafts_take_the_place_of_signed_rows(cx: &mut TestAppContext) {
    check(&signed_drafts_take_the_place_of_signed_rows(cx));
}

#[gpui_kit::test]
fn test_a_draft_keeps_the_number_of_a_row_without_invoices(cx: &mut TestAppContext) {
    check(&a_draft_keeps_the_number_of_a_row_without_invoices(cx));
}

#[gpui_kit::test]
fn test_a_draft_leads_from_the_signed_contract_to_signing(cx: &mut TestAppContext) {
    check(&a_draft_leads_from_the_signed_contract_to_signing(cx));
}
