//! The tickets page in the window.

use soda_core::{EntryField, NoEntry, Signing};

use super::*;
use crate::{
    book::test_support::saved_by_excel,
    contracts::files::test_support::{CONTRACT, pdf},
    tickets::test_support::{ROWS, export_file, ticket_file, tracking_file},
    tickets_page::TicketsPage,
};

impl Harness<'_> {
    /// Opens the page next to a workbook with these rows.
    fn tickets_in(&mut self, rows: &[[&str; 4]]) -> Result<()> {
        let book = self.dir.file("tickets.xlsx", &ticket_file(rows)?)?;
        self.choose("open-workbook", book)?;
        self.click("open-tickets")
    }

    pub(super) fn tickets_page(&mut self) -> Result<Entity<TicketsPage>> {
        self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Tickets(page, _) => Ok(page.clone()),
            _ => bail!("not on the tickets page"),
        })
    }

    /// The tickets in one of the lists.
    pub(super) fn tickets(&mut self, tab: usize) -> Result<Vec<String>> {
        self.click(("tickets-tab", tab))?;
        let page = self.tickets_page()?;
        Ok(self.cx.update(|cx| page.read(cx).shown(cx)))
    }

    pub(super) fn show_ticket(&mut self, key: &str) -> Result<()> {
        let page = self.tickets_page()?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| page.show(key, window, cx));
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    /// Loads the export and takes over the tracking file.
    pub(super) fn track(&mut self) -> Result<()> {
        let export = self.dir.file("export.xlsx", &export_file()?)?;
        let tracking = self.dir.file("tracking.xlsx", &tracking_file()?)?;
        self.choose("tickets-export", export)?;
        self.choose("tickets-take-over", tracking)
    }
}

fn tickets_are_tracked_from_the_export_on(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("tickets-start", cx)?;
    app.tickets_in(&ROWS)?;
    assert!(app.shows("tickets-empty")?);
    assert!(!app.shows("tickets-write")?);
    app.track()?;
    assert!(app.shows("tickets-note")?);
    assert!(!app.shows("tickets-take-over")?, "once is enough");
    assert_eq!(app.tickets(0)?, ["ABC-2", "ABC-4"]);
    assert_eq!(app.tickets(1)?, ["ABC-3"]);
    assert_eq!(app.tickets(2)?, ["ABC-1"]);
    assert_eq!(app.tickets(4)?, ["ABC-6"]);
    // An older one is only tracked when the user wants it.
    app.click("tickets-number")?;
    app.type_text("5")?;
    app.click("tickets-add")?;
    assert_eq!(app.tickets(1)?, ["ABC-3", "ABC-5"]);
    app.show_ticket("ABC-5")?;
    app.click("tickets-comment")?;
    app.type_text("on-invoice only")?;
    app.click("tickets-other-contract")?;
    assert_eq!(app.tickets(5)?, ["ABC-5"]);
    app.click("tickets-back")?;
    app.click("open-tickets")?;
    assert_eq!(app.tickets(5)?, ["ABC-5"], "remembered");
    let page = app.tickets_page()?;
    let store = app.cx.update(|cx| app.soda.read(cx).store.clone());
    let saved = store.borrow().tickets()?;
    let notes = saved.tickets.get("ABC-5").context("no ticket")?;
    assert_eq!(notes.comment, "on-invoice only");
    assert_eq!(notes.no_entry, Some(NoEntry::OtherContract));
    drop(page);
    Ok(())
}

fn tickets_open_in_the_browser(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("tickets-links", cx)?;
    app.load_postings()?;
    app.tickets_in(&ROWS)?;
    app.track()?;
    let opened = |app: &Harness| app.cx.opened_url();
    let address = |key: &str| Some(format!("https://tickets.example/{key}"));
    // The list shows ABC-2 and ABC-4.
    app.click(("tickets-open", 1_usize))?;
    assert_eq!(opened(&app), address("ABC-4"));
    app.show_ticket("ABC-2")?;
    app.click("tickets-open-shown")?;
    assert_eq!(opened(&app), address("ABC-2"));
    app.show_ticket("ABC-4")?;
    let contract = app.dir.file("acme.pdf", &pdf(CONTRACT)?)?;
    app.choose("tickets-contract", contract)?;
    app.click("contracts-open-ticket")?;
    assert_eq!(opened(&app), address("ABC-4"));
    app.click("contracts-back")?;
    app.click("open-tickets")?;
    app.show_ticket("ABC-4")?;
    app.click("tickets-enter")?;
    // The field is below the visible part of the form.
    assert!(app.shows("entries-open-ticket")?);
    Ok(())
}

fn tickets_lead_to_new_rows_and_drafts(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("tickets-enter", cx)?;
    app.load_postings()?;
    app.tickets_in(&ROWS)?;
    app.track()?;
    app.show_ticket("ABC-4")?;
    app.click("tickets-enter")?;
    let drafts = app.drafts()?;
    let (draft, _) = drafts.first().context("no draft")?;
    assert_eq!(draft.get(EntryField::Ticket), Some("ABC-4"));
    assert_eq!(draft.get(EntryField::Signed), Some("no"));
    assert_eq!(app.tickets(0)?, ["ABC-2"], "it waits for the workbook");
    app.show_ticket("ABC-2")?;
    app.click(("tickets-draft", 0_usize))?;
    app.click("sign-confirm")?;
    assert_eq!(app.tickets(0)?, [""; 0]);
    assert_eq!(app.tickets(4)?, ["ABC-2", "ABC-4", "ABC-6"]);
    // The user knows whether a closed ticket was signed.
    app.show_ticket("ABC-3")?;
    app.click("tickets-signed")?;
    assert_eq!(app.tickets(0)?, ["ABC-3"]);
    app.show_ticket("ABC-3")?;
    app.click("tickets-again")?;
    app.show_ticket("ABC-3")?;
    app.click("tickets-cancelled")?;
    let view = app.new_rows()?;
    let signed = app.cx.update(|cx| view.read(cx).list(cx).signed().to_vec());
    let last = signed.last().context("nothing is listed")?;
    assert_eq!(
        (last.draft.as_str(), &last.signing),
        ("Temp-0003", &Signing::Cancelled)
    );
    // The new copy has all of it.
    app.click("tickets-back")?;
    app.tickets_in(&[
        ["ABC-1", "WKZ-9001", "Marketing", "yes"],
        ["ABC-2", "WKZ-9004", "Data", "yes"],
    ])?;
    assert_eq!(app.tickets(2)?, ["ABC-1", "ABC-2"]);
    assert_eq!(app.tickets(5)?, ["ABC-3"], "cancelled");
    Ok(())
}

fn tickets_get_their_contracts(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("tickets-contract", cx)?;
    app.load_postings()?;
    app.tickets_in(&ROWS)?;
    app.track()?;
    app.show_ticket("ABC-4")?;
    let contract = app.dir.file("acme.pdf", &pdf(CONTRACT)?)?;
    app.click("tickets-contract")?;
    app.cx.simulate_path_prompt_response(|_| None);
    app.cx.run_until_parked();
    assert!(
        app.shows("tickets-contract")?,
        "the user changed their mind"
    );
    app.choose("tickets-contract", contract)?;
    app.click("contracts-enter-drafts")?;
    let drafts = app.drafts()?;
    assert_eq!(drafts.len(), 1, "the others are in the workbook");
    for (draft, _) in &drafts {
        assert_eq!(draft.get(EntryField::Ticket), Some("ABC-4"));
        assert_eq!(draft.get(EntryField::Signed), Some("no"));
    }
    Ok(())
}

fn tickets_get_checks_and_answers(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("tickets-checks", cx)?;
    app.tickets_in(&ROWS)?;
    app.track()?;
    app.click("tickets-write")?;
    let folder = app.dir.file("x", b"")?;
    let folder = folder.parent().context("no folder")?.to_owned();
    app.cx
        .simulate_path_prompt_response(|_| Some(vec![folder.clone()]));
    app.cx.run_until_parked();
    assert!(app.shows("tickets-note")?);
    let written = folder.join("Tickets_2026-Q3_2026-09-04.xlsx");
    app.choose("tickets-checks", written)?;
    assert_eq!(app.tickets(2)?, ["ABC-1"], "nobody checked");

    let checked = |finding: &str| -> Result<Vec<u8>> {
        let mut own = vec!["ABC-1"];
        own.resize(13, "");
        own.extend(["46270", finding]);
        let mut writer = rust_xlsxwriter::Workbook::new();
        let sheet = writer.add_worksheet().set_name("OVERVIEW 26-Q3")?;
        crate::book::test_support::fill(sheet, 3, &[&soda_core::OVERVIEW_HEAD, &own])?;
        saved_by_excel(writer.save_to_buffer()?)
    };
    let first = app.dir.file("first.xlsx", &checked("wrong share")?)?;
    app.choose("tickets-checks", first)?;
    assert_eq!(app.tickets(3)?, ["ABC-1"]);
    app.show_ticket("ABC-1")?;
    app.click("tickets-response")?;
    app.type_text("corrected")?;
    app.click("tickets-answer")?;
    assert_eq!(app.tickets(5)?, ["ABC-1"]);

    let other = app.dir.file("other.xlsx", &checked("all good")?)?;
    app.choose("tickets-checks", other.clone())?;
    app.click(("tickets-keep-own", 0_usize))?;
    assert!(!app.shows(("tickets-keep-own", 0_usize))?);
    app.choose("tickets-checks", other)?;
    app.click(("tickets-take-file", 0_usize))?;
    let store = app.cx.update(|cx| app.soda.read(cx).store.clone());
    let saved = store.borrow().tickets()?;
    let check = saved
        .tickets
        .get("ABC-1")
        .and_then(|own| own.checks[0].clone());
    assert_eq!(check.map(|own| own.finding).as_deref(), Some("all good"));
    // A wrong file changes nothing.
    let wrong = app.dir.file("wrong.xlsx", &export_file()?)?;
    app.choose("tickets-checks", wrong)?;
    assert!(app.shows("tickets-error")?);
    Ok(())
}

fn tickets_can_have_nothing_to_enter(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("tickets-nothing", cx)?;
    app.tickets_in(&ROWS)?;
    app.track()?;
    app.show_ticket("ABC-4")?;
    app.click("tickets-nothing")?;
    assert_eq!(app.tickets(5)?, ["ABC-4"]);
    app.show_ticket("ABC-4")?;
    app.click("tickets-take-back")?;
    assert_eq!(app.tickets(0)?, ["ABC-2", "ABC-4"]);
    // The user can also decide once the contract was read.
    app.show_ticket("ABC-4")?;
    let contract = app.dir.file(
        "legal.pdf",
        &pdf("0 | 32 Framework agreement without conditions")?,
    )?;
    app.choose("tickets-contract", contract)?;
    app.click("contracts-other-contract")?;
    app.click("contracts-back")?;
    app.click("open-tickets")?;
    assert_eq!(app.tickets(5)?, ["ABC-4"]);
    // A row that comes later is not hidden.
    app.click("tickets-back")?;
    let row = ["ABC-4", "WKZ-9009", "Data", "yes"];
    app.tickets_in(&[&ROWS[..], &[row]].concat())?;
    assert_eq!(app.tickets(3)?, ["ABC-4"]);
    app.show_ticket("ABC-4")?;
    app.click("tickets-take-back")?;
    assert_eq!(app.tickets(2)?, ["ABC-1", "ABC-4"]);
    // Contracts without a ticket have no such choice.
    app.click("tickets-back")?;
    let contract = app.dir.file("acme.pdf", &pdf(CONTRACT)?)?;
    app.choose("open-contracts", contract)?;
    assert!(!app.shows("contracts-other-contract")?);
    Ok(())
}

#[gpui_kit::test]
fn test_tickets_can_have_nothing_to_enter(cx: &mut TestAppContext) {
    check(&tickets_can_have_nothing_to_enter(cx));
}

#[gpui_kit::test]
fn test_tickets_are_tracked_from_the_export_on(cx: &mut TestAppContext) {
    check(&tickets_are_tracked_from_the_export_on(cx));
}

#[gpui_kit::test]
fn test_tickets_open_in_the_browser(cx: &mut TestAppContext) {
    check(&tickets_open_in_the_browser(cx));
}

#[gpui_kit::test]
fn test_tickets_lead_to_new_rows_and_drafts(cx: &mut TestAppContext) {
    check(&tickets_lead_to_new_rows_and_drafts(cx));
}

#[gpui_kit::test]
fn test_tickets_get_their_contracts(cx: &mut TestAppContext) {
    check(&tickets_get_their_contracts(cx));
}

#[gpui_kit::test]
fn test_tickets_get_checks_and_answers(cx: &mut TestAppContext) {
    check(&tickets_get_checks_and_answers(cx));
}
