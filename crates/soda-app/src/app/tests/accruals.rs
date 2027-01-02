//! The accruals page in a window.

use std::fs;

use anyhow::{Result, bail};
use gpui_kit::{Context, TestAppContext, Window};

use super::{super::*, Harness, check};
use crate::{
    accruals::AccrualTab,
    calculating::test_support::{output_book, output_book_without_q3},
    invoices::test_support::{dated_sap_file, sap_file},
};

impl Harness<'_> {
    /// Opens the accruals of two conditions with 6 EUR open.
    fn accruals(&mut self) -> Result<()> {
        let bytes = output_book(&[["W-1", "", "6", "6"], ["W-2", "Service", "6", ""]])?;
        let book = self.dir.file("accruals.xlsx", &bytes)?;
        self.choose("open-workbook", book)?;
        self.click("open-accruals")
    }

    /// Changes the accruals page.
    fn on_accruals(
        &mut self,
        change: impl FnOnce(&mut AccrualsPage, &mut Window, &mut Context<AccrualsPage>),
    ) -> Result<()> {
        let page = self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Accruals(page, _) => Ok(page.clone()),
            _ => bail!("not on the accruals page"),
        })?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| change(page, window, cx));
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    fn accrual_tab(&mut self, tab: usize) -> Result<()> {
        self.click(("accruals-tab", tab))
    }

    /// Selects the first line of a list.
    fn first_line(&mut self, tab: AccrualTab) -> Result<()> {
        self.on_accruals(|page, window, cx| {
            page.show_tab(tab, cx);
            let index = page.first(cx);
            page.select(index, window, cx);
        })
    }
}

fn accruals_write_a_closing_and_compare_it(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("write-closing", cx)?;
    app.accruals()?;
    assert!(!app.shows("accruals-empty")?, "something is open");
    app.click("accruals-write")?;
    assert!(app.shows("accruals-error")?, "no accounts yet");
    app.accrual_tab(4)?;
    for (id, account) in [
        ("accruals-account-reductions", "81"),
        ("accruals-account-services", "82"),
    ] {
        app.click(id)?;
        app.type_text(account)?;
    }
    app.click("accruals-save-accounts")?;
    let folder = app.dir.path().join("out");
    fs::create_dir_all(&folder)?;
    app.choose("accruals-write", folder.clone())?;
    assert!(app.shows("accruals-written")?);
    assert_eq!(fs::read_dir(&folder)?.count(), 1);
    app.accrual_tab(5)?;
    assert!(app.shows("accruals-empty")?, "nothing changed since");
    // An estimate counts only once it is ticked with a note.
    app.first_line(AccrualTab::Estimates)?;
    app.click("accruals-ifrs")?;
    app.click("accruals-why")?;
    app.type_text("agreed by mail")?;
    app.click("accruals-decide")?;
    assert!(!app.shows("accruals-error")?);
    app.accrual_tab(5)?;
    assert!(!app.shows("accruals-empty")?, "the estimate is new");
    app.click("accruals-back")?;
    app.click("open-accruals")?;
    app.accrual_tab(5)?;
    assert!(!app.shows("accruals-empty")?, "the database knows");
    Ok(())
}

fn accruals_ask_about_earlier_adjustments(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("adjust-closing", cx)?;
    app.accruals()?;
    // June
    app.click(("accruals-month", 6_usize))?;
    app.accrual_tab(4)?;
    app.click("accruals-reason")?;
    app.type_text("risk")?;
    app.click("accruals-add")?;
    assert!(app.shows("accruals-error")?, "it has no amount");
    app.click("accruals-amount")?;
    app.type_text("-70")?;
    app.click("accruals-add")?;
    assert!(!app.shows("accruals-error")?);
    assert!(app.shows("accruals-remove-1")?);
    app.click(("accruals-month", 9_usize))?;
    assert!(app.shows("accruals-unanswered")?);
    app.click("accruals-write")?;
    assert!(!app.shows("accruals-error")?, "the button waits");
    app.click("accruals-keep-1")?;
    assert!(!app.shows("accruals-unanswered")?);
    app.click("accruals-remove-2")?;
    assert!(app.shows("accruals-unanswered")?, "it is asked again");
    app.click("accruals-drop-1")?;
    assert!(!app.shows("accruals-unanswered")?);
    Ok(())
}

fn accruals_take_invoices_from_sap_and_link_a_split(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("sap-closing", cx)?;
    app.accruals()?;
    assert!(
        app.shows("accruals-no-sap")?,
        "the workbook may be out of date"
    );
    app.click("accruals-back")?;
    let broken = app.dir.file("broken.xlsx", b"no workbook")?;
    app.choose("open-postings", broken)?;
    assert!(app.shows("open-error")?);
    // W-9 is an old number; its invoice belongs to W-1.
    let postings = [("W-9/26Q3", -6), ("Bonus Q3", -30), ("Something", 1)];
    let file = app.dir.file("sap.xlsx", &sap_file(&postings)?)?;
    app.choose("open-postings", file)?;
    assert!(app.shows("open-note")?);
    app.click("open-accruals")?;
    assert!(!app.shows("accruals-no-sap")?);
    assert!(
        app.shows("accruals-strangers")?,
        "W-9 is not in the workbook"
    );
    app.accrual_tab(6)?;
    assert!(app.shows("accruals-sap")?);
    for (id, text) in [
        ("accruals-link-from", "W-9"),
        ("accruals-link-to", "W-8"),
        ("accruals-link-note", "split"),
    ] {
        app.click(id)?;
        app.type_text(text)?;
    }
    app.click("accruals-link")?;
    assert!(app.shows("accruals-error")?, "there is no W-8");
    app.on_accruals(|page, window, cx| page.set_link_target("W-1", window, cx))?;
    app.click("accruals-link")?;
    assert!(!app.shows("accruals-error")?);
    assert!(app.shows(("accruals-remove-link", 0_usize))?);
    assert!(!app.shows("accruals-strangers")?);
    app.click("accruals-back")?;
    app.click("open-outputs")?;
    assert!(app.shows("outputs-sap")?);
    app.click("outputs-back")?;
    app.click("open-accruals")?;
    app.accrual_tab(6)?;
    assert!(!app.shows("accruals-foreign")?, "all are in euros");
    app.click(("accruals-remove-link", 0_usize))?;
    assert!(!app.shows(("accruals-remove-link", 0_usize))?);
    Ok(())
}

fn accruals_keep_a_cut_off_for_each_closing(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("cut-off", cx)?;
    let postings = [("W-1/26Q3", -6, 46_290), ("W-1/26Q3", 1, 46_300)];
    let file = app.dir.file("sap.xlsx", &dated_sap_file(&postings)?)?;
    app.choose("open-postings", file)?;
    app.accruals()?;
    let typed = |app: &mut Harness<'_>, text: &'static str| {
        app.on_accruals(|page, window, cx| page.type_cut_off(text, window, cx))
    };
    let day = |app: &mut Harness<'_>| -> Result<u32> {
        let mut day = 0;
        app.on_accruals(|page, _, cx| day = page.cut_off_day(cx))?;
        Ok(day)
    };
    assert_eq!(day(&mut app)?, 20_726);
    assert!(!app.shows("accruals-short")?);
    app.accrual_tab(8)?;
    assert!(!app.shows("accruals-empty")?, "the correction came later");
    typed(&mut app, "31.08.2026")?;
    assert!(app.shows("accruals-cut-off-wrong")?);
    assert_eq!(day(&mut app)?, 20_726, "the last good day counts");
    typed(&mut app, "05.10.2026")?;
    assert!(!app.shows("accruals-cut-off-wrong")?);
    assert!(app.shows("accruals-empty")?);
    assert_eq!(day(&mut app)?, 20_731);
    typed(&mut app, "06.10.2026")?;
    assert!(app.shows("accruals-short")?);
    app.click(("accruals-month", 6_usize))?;
    assert_eq!(day(&mut app)?, 20_634);
    app.click(("accruals-month", 9_usize))?;
    assert_eq!(day(&mut app)?, 20_732, "it is remembered");
    typed(&mut app, "")?;
    assert_eq!(day(&mut app)?, 20_726);
    Ok(())
}

#[gpui_kit::test]
fn test_accruals_keep_a_cut_off_for_each_closing(cx: &mut TestAppContext) {
    check(&accruals_keep_a_cut_off_for_each_closing(cx));
}

fn accruals_suggest_a_split(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("suggest-split", cx)?;
    let bytes = output_book(&[["W-1", "", "0", "7"], ["W-2", "", "7", ""]])?;
    let book = app.dir.file("accruals.xlsx", &bytes)?;
    app.choose("open-workbook", book)?;
    app.click("open-accruals")?;
    app.accrual_tab(6)?;
    app.click(("accruals-fill-link", 0_usize))?;
    app.click("accruals-link-note")?;
    app.type_text("split into two rows")?;
    app.click("accruals-link")?;
    assert!(!app.shows("accruals-error")?);
    assert!(
        !app.shows(("accruals-fill-link", 0_usize))?,
        "it is settled"
    );
    assert!(app.shows(("accruals-remove-link", 0_usize))?);
    Ok(())
}

#[gpui_kit::test]
fn test_accruals_take_invoices_from_sap_and_link_a_split(cx: &mut TestAppContext) {
    check(&accruals_take_invoices_from_sap_and_link_a_split(cx));
}

fn accruals_estimate_until_nothing_was_bought(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("missing-reports", cx)?;
    let bytes = output_book_without_q3(&[["W-1", "", "0", ""]])?;
    let book = app.dir.file("accruals.xlsx", &bytes)?;
    app.choose("open-workbook", book)?;
    app.click("open-accruals")?;
    app.first_line(AccrualTab::Missing)?;
    app.click("accruals-no-purchases")?;
    app.click("accruals-why")?;
    app.type_text("delisted in July")?;
    app.click("accruals-decide")?;
    assert!(!app.shows("accruals-error")?);
    let mut estimated = true;
    app.on_accruals(|page, _, cx| estimated = page.is_estimated(cx))?;
    assert!(!estimated, "nothing was bought");
    Ok(())
}

#[gpui_kit::test]
fn test_accruals_estimate_until_nothing_was_bought(cx: &mut TestAppContext) {
    check(&accruals_estimate_until_nothing_was_bought(cx));
}

#[gpui_kit::test]
fn test_accruals_suggest_a_split(cx: &mut TestAppContext) {
    check(&accruals_suggest_a_split(cx));
}

#[gpui_kit::test]
fn test_accruals_write_a_closing_and_compare_it(cx: &mut TestAppContext) {
    check(&accruals_write_a_closing_and_compare_it(cx));
}

#[gpui_kit::test]
fn test_accruals_ask_about_earlier_adjustments(cx: &mut TestAppContext) {
    check(&accruals_ask_about_earlier_adjustments(cx));
}
