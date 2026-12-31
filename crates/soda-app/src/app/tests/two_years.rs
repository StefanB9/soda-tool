//! The workbooks of two years in the window.

use soda_core::{EntryDraft, EntryField};

use super::*;
use crate::{
    contracts::{
        ContractTab,
        files::test_support::{CONTRACT, pdf},
    },
    entries::{
        EntryStatus,
        files::test_support::{entry_workbook, of_last_year},
    },
    tickets::test_support::{ROWS as TICKETS, ticket_file},
};

const ROWS: [[&str; 3]; 2] = [
    ["WKZ-9001", "Marketing", "0.09"],
    ["WKZ-9002", "Data", "0.03"],
];

impl Harness<'_> {
    /// Chooses the workbooks of 2026 and 2025.
    fn choose_both(&mut self, this: &[u8], last: &[u8]) -> Result<()> {
        let this = self.dir.file("this.xlsx", this)?;
        let last = self.dir.file("last.xlsx", &of_last_year(last)?)?;
        self.choose("open-workbook", this)?;
        self.choose("open-last-year", last)
    }

    fn open_contract(&mut self) -> Result<()> {
        let contract = self.dir.file("acme.pdf", &pdf(CONTRACT)?)?;
        self.choose("open-contracts", contract)
    }

    /// The only new row of the year shown.
    fn only_draft(&mut self) -> Result<(EntryDraft, EntryStatus)> {
        let mut drafts = self.drafts()?;
        let draft = drafts.pop().context("no new row")?;
        assert_eq!(drafts, [], "only one");
        Ok(draft)
    }
}

fn contracts_are_entered_for_both_years(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("both-years", cx)?;
    app.load_postings()?;
    let book = entry_workbook(&ROWS)?;
    app.choose_both(&book, &book)?;
    app.open_contract()?;
    // The contract is only for 2026.
    app.click(("contracts-for", 2_usize))?;
    app.condition(ContractTab::Open, 0)?;
    app.click("contracts-enter")?;
    let (this, status) = app.only_draft()?;
    assert_eq!(status, EntryStatus::Unconfirmed);
    app.click(("contracts-year", 2025_usize))?;
    let (last, status) = app.only_draft()?;
    assert_eq!(status, EntryStatus::Unconfirmed, "each one is confirmed");
    for field in [EntryField::Number, EntryField::ContractYear] {
        assert_eq!(this.get(field), last.get(field));
    }
    assert_ne!(this.get(EntryField::From), last.get(EntryField::From));

    // Each year has its own file.
    let page = app.new_rows()?;
    app.cx.update_window(app.window, |_, window, cx| {
        page.update(cx, |page, cx| {
            let item = page.list(cx).items().into_iter().next();
            if let Some(item) = item {
                page.show(item, window, cx);
            }
        });
    })?;
    app.click("entries-confirm")?;
    app.click("entries-write")?;
    let folder = app.dir.file("x", b"")?;
    let folder = folder.parent().context("no folder")?.to_owned();
    let answer = folder.clone();
    app.cx.simulate_path_prompt_response(|_| Some(vec![answer]));
    app.cx.run_until_parked();
    assert!(folder.join("New_conditions_2025_2026-09-04.xlsx").exists());
    assert_eq!(app.only_draft()?.1, EntryStatus::Written);
    app.click(("contracts-year", 2026_usize))?;
    assert_eq!(app.only_draft()?.1, EntryStatus::Unconfirmed);
    // With the workbook of 2025 alone, only its row is on the list.
    app.click("contracts-back")?;
    app.click("open-last-year-remove")?;
    app.open_contract()?;
    assert!(!app.shows("contracts-for-note")?);
    assert_eq!(app.lines()?, 1);
    Ok(())
}

fn a_row_can_be_entered_for_the_other_year_later(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("both-later", cx)?;
    app.load_postings()?;
    let book = entry_workbook(&ROWS)?;
    app.choose_both(&book, &book)?;
    app.open_contract()?;
    app.click(("contracts-for", 1_usize))?;
    app.condition(ContractTab::Open, 0)?;
    app.click("contracts-enter")?;
    let (this, _) = app.only_draft()?;
    app.click(("contracts-year", 2025_usize))?;
    assert_eq!(app.lines()?, 0);
    app.click(("contracts-year", 2026_usize))?;
    app.click("entries-copy")?;
    assert!(!app.shows("entries-copy")?, "once is enough");
    app.click(("contracts-year", 2025_usize))?;
    let (last, _) = app.only_draft()?;
    assert_eq!(this.get(EntryField::Number), last.get(EntryField::Number));
    Ok(())
}

fn tickets_ask_for_their_year(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("both-tickets", cx)?;
    app.load_postings()?;
    let last = ticket_file(&[["ABC-1", "WKZ-9001", "Marketing", "yes"]])?;
    app.choose_both(&ticket_file(&TICKETS)?, &last)?;
    app.click("open-tickets")?;
    app.track()?;
    app.show_ticket("ABC-4")?;
    assert!(app.shows("tickets-for-note")?, "nobody knows the year");
    assert!(!app.shows("tickets-enter")?);
    app.click(("tickets-for", 2_usize))?;
    assert!(!app.shows("tickets-for-note")?);
    app.click("tickets-enter")?;
    let (draft, _) = app.only_draft()?;
    assert_eq!(draft.get(EntryField::Ticket), Some("ABC-4"));
    app.click(("tickets-year", 2026_usize))?;
    assert_eq!(app.lines()?, 0, "the older year comes first");
    // The other year is still open.
    assert_eq!(app.tickets(0)?, ["ABC-2", "ABC-4"]);
    app.show_ticket("ABC-4")?;
    app.click("tickets-enter")?;
    assert_eq!(app.lines()?, 1);
    assert_eq!(app.tickets(0)?, ["ABC-2"]);

    // A contract of a ticket says it as well.
    app.show_ticket("ABC-6")?;
    app.show_ticket("ABC-2")?;
    app.click(("tickets-draft", 0_usize))?;
    app.click("sign-confirm")?;
    assert_eq!(app.tickets(0)?, [""; 0]);
    Ok(())
}

fn the_same_year_is_refused(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("both-same", cx)?;
    let book = app.dir.file("one.xlsx", &ticket_file(&TICKETS)?)?;
    app.choose("open-workbook", book.clone())?;
    app.choose("open-last-year", book)?;
    app.click("open-tickets")?;
    assert!(app.shows("open-error")?);
    app.click("open-last-year-remove")?;
    app.click("open-tickets")?;
    app.tickets_page()?;
    Ok(())
}

#[gpui_kit::test]
fn test_contracts_are_entered_for_both_years(cx: &mut TestAppContext) {
    check(&contracts_are_entered_for_both_years(cx));
}

#[gpui_kit::test]
fn test_a_row_can_be_entered_for_the_other_year_later(cx: &mut TestAppContext) {
    check(&a_row_can_be_entered_for_the_other_year_later(cx));
}

#[gpui_kit::test]
fn test_tickets_ask_for_their_year(cx: &mut TestAppContext) {
    check(&tickets_ask_for_their_year(cx));
}

#[gpui_kit::test]
fn test_the_same_year_is_refused(cx: &mut TestAppContext) {
    check(&the_same_year_is_refused(cx));
}
