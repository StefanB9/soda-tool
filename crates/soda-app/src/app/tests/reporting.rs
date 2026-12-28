//! The page with the suppliers' reports in the window.

use soda_core::{ReportPeriod, Rhythm};

use super::*;
use crate::{
    entries::files::test_support::entry_workbook,
    reporting_page::{ReportItem, ReportingPage},
};

const TODAY: u32 = 20_700;

impl Harness<'_> {
    /// Opens the page next to a workbook with Acme.
    fn reporting(&mut self) -> Result<()> {
        let rows = [["WKZ-9001", "Marketing", "0.09"]];
        let book = self.dir.file("reporting.xlsx", &entry_workbook(&rows)?)?;
        self.choose("open-workbook", book)?;
        self.click("open-reporting")
    }

    fn reporting_page(&mut self) -> Result<Entity<ReportingPage>> {
        self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Reporting(page, _) => Ok(page.clone()),
            _ => bail!("not on the page with the reports"),
        })
    }

    fn report_lines(&mut self, tab: usize) -> Result<Vec<ReportItem>> {
        self.click(("reporting-tab", tab))?;
        let page = self.reporting_page()?;
        Ok(self.cx.update(|cx| page.read(cx).shown(cx)))
    }

    fn select_report(&mut self, item: ReportItem) -> Result<()> {
        let page = self.reporting_page()?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| page.select(Some(item), window, cx));
        })?;
        self.cx.run_until_parked();
        Ok(())
    }
}

fn quarter(supplier: &str, number: u8) -> Result<ReportItem> {
    let period = ReportPeriod::new(2026, number * 3 - 2, number * 3).context("no quarter")?;
    Ok(ReportItem::Report(supplier.to_owned(), period))
}

fn reports_are_tracked_by_supplier_and_period(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("reporting", cx)?;
    app.reporting()?;
    // The page starts with who reports.
    app.click("reporting-confirm-all")?;
    assert!(!app.shows("reporting-confirm-all")?);
    app.click("reporting-name")?;
    app.type_text("Bolt")?;
    app.click("reporting-add")?;
    assert_eq!(app.report_lines(5)?.len(), 2);
    // Acme's row has a figure in each quarter; Bolt has no row.
    assert_eq!(app.report_lines(3)?.len(), 4);
    let missing = app.report_lines(0)?;
    assert_eq!(missing, [quarter("Bolt", 1)?, quarter("Bolt", 2)?]);
    assert_eq!(app.report_lines(4)?.len(), 2, "Q3 and Q4 are not over");
    app.report_lines(0)?;
    app.select_report(quarter("Bolt", 1)?)?;
    app.click("reporting-note")?;
    app.type_text("reminded twice")?;
    app.click("reporting-requested")?;
    // The next one is shown.
    app.click("reporting-arrived")?;
    assert!(app.shows("reporting-empty")?);
    assert_eq!(app.report_lines(1)?, [quarter("Bolt", 1)?]);
    assert_eq!(app.report_lines(2)?, [quarter("Bolt", 2)?]);
    // The user knows that something is missing in the workbook.
    app.report_lines(3)?;
    app.select_report(quarter("Acme", 2)?)?;
    app.click("reporting-requested")?;
    assert_eq!(app.report_lines(1)?.len(), 2);
    app.click("reporting-back")?;
    app.click("open-reporting")?;
    assert_eq!(app.report_lines(1)?.len(), 2, "remembered");
    let store = app.cx.update(|cx| app.soda.read(cx).store.clone());
    let saved = store.borrow().reporting()?;
    let period = ReportPeriod::new(2026, 1, 3).context("no quarter")?;
    let status = saved.reports.get(&("Bolt".to_owned(), period));
    let status = status.context("nothing is saved")?;
    assert_eq!(
        (status.requested, status.note.as_str()),
        (Some(TODAY), "reminded twice")
    );
    // It is not asked for any longer.
    app.report_lines(5)?;
    app.select_report(ReportItem::Sender("Bolt".to_owned()))?;
    app.click("reporting-never")?;
    assert_eq!(app.report_lines(0)?, []);
    Ok(())
}

fn opened_reports_have_arrived(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("arrivals", cx)?;
    let store = app.cx.update(|cx| app.soda.read(cx).store.clone());
    store
        .borrow_mut()
        .save_report_senders([("Bolt", Some(Rhythm::Quarterly))])?;
    app.open_report("")?;
    assert!(
        store.borrow().reporting()?.reports.is_empty(),
        "nobody confirmed Bolt"
    );
    app.click("reports-confirm-all")?;
    let saved = store.borrow().reporting()?;
    let arrived: Vec<_> = saved
        .reports
        .iter()
        .map(|((supplier, period), status)| (supplier.as_str(), period.months(), status.arrived))
        .collect();
    let expected = [("Bolt", (4, 6), Some(TODAY)), ("Bolt", (7, 9), Some(TODAY))];
    assert_eq!(arrived, expected);
    Ok(())
}

#[gpui_kit::test]
fn test_reports_are_tracked_by_supplier_and_period(cx: &mut TestAppContext) {
    check(&reports_are_tracked_by_supplier_and_period(cx));
}

#[gpui_kit::test]
fn test_opened_reports_have_arrived(cx: &mut TestAppContext) {
    check(&opened_reports_have_arrived(cx));
}
