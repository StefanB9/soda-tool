mod accruals;
mod calculate;
mod columns;
mod contracts;
mod drafts;
mod entries;
mod new_suppliers;
mod outputs;
mod replaced;
mod reporting;
mod results;
mod supplements;
mod tickets;
mod two_years;

use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use gpui_kit::{
    AnyWindowHandle, ClipboardItem, ElementId, TestAppContext, base::Root, px, size,
    test::TestWindowExt,
};

use super::*;
use crate::{
    book::{
        Book,
        test_support::{TempDir, report_book, report_file, workbook},
    },
    checking::test_support::check_book_with,
    reports::EntryState,
    review::{AutoshipPage, ReportsPage},
    session::{State, Tab},
    sources::test_support::volume_file,
};

const SALES: &str = "Autoship - Sales Price";
const QUERY: &str = "manufacturer,supplier,quarter,sales,list,net1
ACME,ACME,2026-04-01,100,110,90
ACME,ACME,2026-07-01,150,160,140
BOLT,BOLT,2026-04-01,40,44,36
BOLT,BOLT,2026-07-01,44,48,40
DUNE,DUNE,2026-07-01,1,1,1
";

/// The app in a test window.
struct Harness<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    soda: Entity<Soda>,
    dir: TempDir,
}

impl<'a> Harness<'a> {
    fn new(name: &str, cx: &'a mut TestAppContext) -> Result<Self> {
        cx.update(gpui_kit::init);
        let store = Store::in_memory()?;
        let today = Today {
            day: 20_700,
            quarter: Quarter::new(2026, 3).context("Q3")?,
        };
        let mut soda = None;
        let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
            let view = cx.new(|cx| Soda::new(store, today, None, window, cx));
            soda = Some(view.clone());
            Root::new(view, window, cx)
        });
        Ok(Self {
            window: window.into(),
            soda: soda.context("no window")?,
            cx,
            dir: TempDir::new(name)?,
        })
    }

    fn click(&mut self, id: impl Into<ElementId>) -> Result<()> {
        let id = id.into();
        self.cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            if window.try_find(id.clone()).is_none() {
                bail!("{id} is not shown");
            }
            window.click(id, cx);
            Ok(())
        })??;
        self.cx.run_until_parked();
        Ok(())
    }

    fn shows(&mut self, id: impl Into<ElementId>) -> Result<bool> {
        self.cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
    }

    fn choose(&mut self, id: &'static str, path: PathBuf) -> Result<()> {
        self.click(id)?;
        self.cx.simulate_path_prompt_response(|_| Some(vec![path]));
        self.cx.run_until_parked();
        Ok(())
    }

    /// Opens a workbook with Acme, Bolt, a second Bolt row and Dune.
    fn open(&mut self) -> Result<PathBuf> {
        let book = self.dir.file(
            "book.xlsx",
            &workbook(&[
                ["1", "Acme", SALES, "", "100", "", "", "EUR"],
                ["2", "Bolt", SALES, "", "40", "43", "", "EUR"],
                [
                    "2",
                    "Bolt",
                    "USD - Autoship Sales Price",
                    "",
                    "",
                    "",
                    "",
                    "USD",
                ],
                ["4", "Dune", SALES, "", "", "", "", "EUR"],
            ])?,
        )?;
        let result = self.dir.file("result.csv", QUERY.as_bytes())?;
        self.choose("open-workbook", book.clone())?;
        self.choose("open-result", result)?;
        self.click("open-review")?;
        Ok(book)
    }

    fn review(&mut self) -> Result<Entity<Review>> {
        self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Review(review, _) => Ok(review.clone()),
            _ => bail!("not in the review"),
        })
    }

    fn autoship(&mut self) -> Result<Entity<AutoshipPage>> {
        let review = self.review()?;
        let page = self.cx.update(|cx| review.read(cx).autoship().cloned());
        page.context("no autoshipment page")
    }

    fn reports(&mut self) -> Result<Entity<ReportsPage>> {
        let review = self.review()?;
        let page = self.cx.update(|cx| review.read(cx).reports().cloned());
        page.context("no report page")
    }

    fn entries(&mut self) -> Result<Vec<EntryState>> {
        let page = self.reports()?;
        Ok(self.cx.update(|cx| {
            let entries = page.read(cx).review(cx).entries();
            entries.iter().map(|entry| entry.state).collect()
        }))
    }

    /// Opens Bolt's report, without a query result.
    fn open_report(&mut self, extra: &str) -> Result<PathBuf> {
        let book = self.dir.file("book.xlsx", &report_book()?)?;
        let report = self.dir.file("bolt.xlsx", &report_file(extra)?)?;
        self.choose("open-workbook", book.clone())?;
        self.choose("open-reports", report)?;
        self.click("open-review")?;
        Ok(book)
    }

    fn select_entry(&mut self, index: usize) -> Result<()> {
        let page = self.reports()?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| page.select(index, window, cx));
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    fn save(&mut self, name: &str) -> Result<Book> {
        let target = self.dir.path().join(name);
        self.click("review-save")?;
        let chosen = target.clone();
        self.cx.simulate_new_path_selection(|_| Some(chosen));
        self.cx.run_until_parked();
        assert!(self.shows("review-saved")?);
        Book::open(std::fs::read(&target)?)
    }

    /// Checks a workbook where these conditions have no figures.
    fn check(&mut self, lost: &[&str]) -> Result<()> {
        self.check_with(lost, "0.02")
    }

    /// The same with another discount in each condition.
    fn check_with(&mut self, lost: &[&str], discount: &str) -> Result<()> {
        let book = self
            .dir
            .file("check.xlsx", &check_book_with(lost, discount)?)?;
        self.choose("open-workbook", book)?;
        self.click("open-check")
    }

    /// Selects a finding by its position.
    fn select_finding(&mut self, index: usize) -> Result<()> {
        let page = self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Check(page, _) => Ok(page.clone()),
            _ => bail!("not on the check page"),
        })?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| page.select(index, window, cx));
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    fn type_text(&mut self, text: &str) -> Result<()> {
        self.cx
            .update_window(self.window, |_, window, cx| window.input(text, cx))?;
        self.cx.run_until_parked();
        Ok(())
    }

    fn states(&mut self) -> Result<Vec<State>> {
        let review = self.autoship()?;
        Ok(self.cx.update(|cx| {
            let lines = review.read(cx).session(cx).lines();
            lines.iter().map(|line| line.state).collect()
        }))
    }

    fn select(&mut self, index: usize) -> Result<()> {
        let review = self.autoship()?;
        self.cx.update_window(self.window, |_, window, cx| {
            review.update(cx, |review, cx| review.select(index, window, cx));
        })?;
        self.cx.run_until_parked();
        Ok(())
    }
}

fn open_keeps_the_query_and_copies_it_for_the_year(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("query", cx)?;
    assert!(!app.shows("open-copy-2026")?, "no query yet");
    app.cx
        .write_to_clipboard(ClipboardItem::new_string("select 1".to_owned()));
    app.click("open-paste")?;
    assert!(app.shows("open-error")?, "a text without a year");
    app.cx.write_to_clipboard(ClipboardItem::new_string(
        "where day >= '2025-01-01'".to_owned(),
    ));
    app.click("open-paste")?;
    assert!(!app.shows("open-error")?);
    app.click("open-copy-2026")?;
    let copied = app.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("where day >= '2026-01-01'"));
    Ok(())
}

fn check_accepts_a_finding_until_it_gets_worse(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("check", cx)?;
    app.check(&["W-2"])?;
    app.select_finding(0)?;
    app.click("accept-save")?;
    app.click(("check-tab", 4_usize))?;
    assert!(app.shows("check-empty")?, "a reason is needed");
    app.select_finding(0)?;
    app.click("accept-reason")?;
    app.type_text("no sales")?;
    app.click("accept-save")?;
    assert!(!app.shows("check-empty")?, "it is accepted");
    app.click("check-back")?;
    app.check(&["W-2"])?;
    assert!(app.shows("check-empty")?, "still accepted");
    app.select_finding(0)?;
    assert!(app.shows("accept-undo")?);
    app.click("check-back")?;
    app.check(&["W-2", "W-3"])?;
    app.select_finding(0)?;
    // Only the one that joined is open, and it is ticked already.
    assert!(!app.shows(("accept-note", 0_usize))?);
    assert!(app.shows(("accept-note", 1_usize))?, "W-2 keeps its reason");
    app.click("accept-reason")?;
    app.type_text("delisted")?;
    app.click("accept-save")?;
    assert!(app.shows("check-empty")?, "both have a reason");
    app.select_finding(0)?;
    assert!(!app.shows("accept-undo")?, "nothing is ticked");
    app.click(("accept-condition", 1_usize))?;
    app.click("accept-undo")?;
    assert!(!app.shows("check-empty")?, "it is open again");
    app.select_finding(0)?;
    // The open one is ticked already.
    app.click(("accept-condition", 1_usize))?;
    assert!(!app.shows("accept-undo")?, "one of them is open");
    app.click("accept-reason")?;
    app.type_text("both")?;
    app.click("accept-save")?;
    assert!(app.shows("check-empty")?, "one reason for two");
    Ok(())
}

fn check_asks_once_about_a_high_discount(cx: &mut TestAppContext) -> Result<()> {
    let unusual = ("check-tab", 1_usize);
    let mut app = Harness::new("discounts", cx)?;
    app.check(&[])?;
    assert!(!app.shows("check-first-discounts")?, "only in its list");
    app.click(unusual)?;
    assert!(app.shows("check-first-discounts")?);
    assert!(app.shows("check-empty")?);
    for _ in 0..2 {
        app.click("check-back")?;
        app.check_with(&[], "0.2")?;
        app.click(unusual)?;
        assert!(!app.shows("check-first-discounts")?);
        assert!(!app.shows("check-empty")?, "it stays until it is confirmed");
    }
    // The error of the sheet "Pivot" comes first.
    app.select_finding(1)?;
    assert!(!app.shows("accept-save")?, "no reason is needed");
    app.click("check-confirm")?;
    assert!(app.shows("check-empty")?);
    app.click(("check-tab", 4_usize))?;
    app.select_finding(1)?;
    app.click("check-confirm")?;
    app.click(unusual)?;
    assert!(!app.shows("check-empty")?, "it was taken back");
    app.select_finding(1)?;
    app.click("check-confirm")?;
    app.click("check-back")?;
    app.check_with(&[], "0.2")?;
    app.click(unusual)?;
    assert!(app.shows("check-empty")?, "it is known now");
    Ok(())
}

fn changes_compare_with_the_last_copy(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("changes", cx)?;
    app.check(&["W-2"])?;
    app.click("check-changes")?;
    assert!(app.shows("changes-first")?, "there is no earlier copy");
    for _ in 0..2 {
        app.click("check-back")?;
        app.check(&["W-2", "W-3"])?;
        assert!(!app.shows("changes-copy")?, "findings come first");
        app.click("check-changes")?;
        assert!(app.shows("changes-copy")?);
        assert!(!app.shows("changes-empty")?, "W-3 is new");
        assert!(!app.shows("change-fields")?);
        app.click(("change-row", 0_usize))?;
        assert!(app.shows("change-fields")?);
    }
    app.click(("check-tab", 0_usize))?;
    assert!(!app.shows("changes-copy")?);
    Ok(())
}

fn check_remembers_source_files(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("source-files", cx)?;
    app.check(&[])?;
    app.click(("check-tab", 2_usize))?;
    assert!(app.shows("check-empty")?, "no file was chosen");
    let wrong = app.dir.file("wrong.xlsx", &report_book()?)?;
    app.choose("sources-choose", wrong)?;
    assert!(app.shows("check-error")?, "it has no data for the workbook");
    let volumes = app.dir.file("volumes.xlsx", &volume_file("120")?)?;
    app.choose("sources-choose", volumes)?;
    assert!(!app.shows("check-error")?);
    assert!(!app.shows("check-empty")?, "September differs");
    app.click("check-back")?;
    app.check(&[])?;
    assert!(!app.shows("sources-choose")?, "findings come first");
    app.click(("check-tab", 2_usize))?;
    assert!(!app.shows("check-empty")?, "the file is remembered");
    Ok(())
}

fn check_says_why_a_workbook_is_refused(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("refused", cx)?;
    let book = app.dir.file("book.xlsx", &report_book()?)?;
    app.choose("open-workbook", book)?;
    app.click("open-check")?;
    assert!(app.shows("open-error")?);
    Ok(())
}

fn open_says_what_is_wrong_with_a_file(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("wrong", cx)?;
    let text = app.dir.file("text.csv", b"a,b\n1,2\n")?;
    app.choose("open-workbook", text.clone())?;
    app.choose("open-result", text)?;
    app.click("open-review")?;
    assert!(app.review().is_err());
    assert!(app.shows("open-error")?);
    Ok(())
}

fn review_confirms_ticks_and_saves_a_copy(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("save", cx)?;
    let source = app.open()?;
    assert_eq!(app.states()?, [State::Unconfirmed; 4]);
    app.click("review-confirm-all")?;
    assert_eq!(
        app.states()?,
        [
            State::Ready,
            State::Differs,
            State::Unconfirmed,
            State::Unconfirmed
        ]
    );
    assert!(!app.shows("review-confirm-all")?, "nothing left to confirm");
    app.click(("review-tab", 2_usize))?;
    let page = app.autoship()?;
    assert_eq!(app.cx.update(|cx| page.read(cx).tab(cx)), Tab::Differs);
    app.click(("review-tick", 1_usize))?;
    let filled = app.save("filled.xlsx")?;
    let quarter = Quarter::new(2026, 3).context("Q3")?;
    let amounts: Vec<_> = filled
        .rows()
        .iter()
        .map(|row| row.figure(quarter).amount())
        .collect();
    assert_eq!(amounts, [Some(150.into()), Some(44.into()), None, None]);
    app.click("review-save")?;
    app.cx.simulate_new_path_selection(|_| Some(source));
    app.cx.run_until_parked();
    assert!(app.shows("review-error")?, "the source is refused");
    Ok(())
}

fn review_remembers_decisions(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("remember", cx)?;
    app.open()?;
    app.select(2)?;
    app.click("detail-confirm")?;
    app.select(3)?;
    app.click("detail-confirm")?;
    app.click("detail-basis-list")?;
    let expected = [
        State::Unconfirmed,
        State::Unconfirmed,
        State::Skipped,
        State::Ready,
    ];
    assert_eq!(app.states()?, expected);
    app.click("detail-skip")?;
    app.click("review-back")?;
    app.open()?;
    assert_eq!(
        app.states()?,
        [
            State::Unconfirmed,
            State::Unconfirmed,
            State::Skipped,
            State::Skipped
        ]
    );
    Ok(())
}

fn review_changes_the_quarter(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("quarter", cx)?;
    app.open()?;
    app.click("review-confirm-all")?;
    assert!(app.shows("review-unfinished")?, "today is in the quarter");
    app.click(("review-quarter", 2_usize))?;
    assert_eq!(app.states()?.first(), Some(&State::Same));
    assert!(!app.shows("review-unfinished")?);
    Ok(())
}

/// The figures of Bolt's rows in the third quarter's columns.
fn third_quarter(book: &Book) -> Result<Vec<Option<String>>> {
    let sheets = book.supplier_sheets()?;
    let figures = sheets.rows.iter().flat_map(|row| {
        [13, 14].map(|column| {
            let amount = row.figures.get(&column).and_then(soda_core::Figure::amount);
            amount.map(|amount| amount.normalize().to_string())
        })
    });
    Ok(figures.collect())
}

fn reports_are_confirmed_filled_and_remembered(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("reports", cx)?;
    app.open_report("")?;
    assert!(!app.shows(("review-page", 0_usize))?, "no query result");
    let differs = EntryState::Differs;
    assert_eq!(
        app.entries()?,
        [EntryState::Unconfirmed, EntryState::Waiting, differs]
    );
    app.click("reports-confirm-all")?;
    assert_eq!(app.entries()?, [EntryState::Ready, differs]);
    app.click(("reports-tab", 2_usize))?;
    app.click(("reports-tick", 1_usize))?;
    let filled = app.save("filled.xlsx")?;
    let text = |text: &str| Some(text.to_owned());
    assert_eq!(third_quarter(&filled)?, [None, text("30"), None, text("3")]);
    app.click("review-back")?;
    app.click("open-reports-remove")?;
    app.open_report("")?;
    assert_eq!(app.entries()?, [EntryState::Ready, differs]);
    Ok(())
}

fn reports_let_the_user_choose_the_vat_column(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("vat", cx)?;
    app.open_report("")?;
    app.select_entry(0)?;
    app.click(("panel-confirm", 0_usize))?;
    app.select_entry(0)?;
    app.click(("panel-vat", 0_usize))?;
    let filled = app.save("filled.xlsx")?;
    let text = |text: &str| Some(text.to_owned());
    assert_eq!(third_quarter(&filled)?, [text("30"), None, None, text("9")]);
    app.click("panel-vat-rule")?;
    let filled = app.save("again.xlsx")?;
    assert_eq!(third_quarter(&filled)?, [None, text("30"), None, text("9")]);
    Ok(())
}

fn reports_and_autoshipments_share_a_review(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("both", cx)?;
    let result = app.dir.file("result.csv", QUERY.as_bytes())?;
    app.choose("open-result", result)?;
    app.open_report("NEW")?;
    app.click("review-confirm-all")?;
    app.click(("review-page", 1_usize))?;
    assert!(!app.shows("reports-confirm-all")?, "NEW has no row yet");
    app.select_entry(0)?;
    app.click(("panel-confirm", 0_usize))?;
    assert!(app.entries()?.contains(&EntryState::Open));
    assert!(!app.shows("review-split")?);
    app.click(("review-quarter", 2_usize))?;
    assert!(app.shows("review-split")?, "the split is for Q3");
    assert_eq!(app.states()?, [State::Same]);
    app.click(("review-quarter", 3_usize))?;
    let filled = app.save("filled.xlsx")?;
    let quarter = Quarter::new(2026, 3).context("Q3")?;
    let row = filled.rows().first().context("no row")?;
    assert_eq!(row.figure(quarter).amount(), Some(150.into()));
    assert_eq!(
        third_quarter(&filled)?,
        [None, None, None, Some("9".to_owned())],
        "Bolt still has an open point"
    );
    Ok(())
}

/// `gpui_kit::test` ignores a returned error, so every test asserts it.
fn check(result: &Result<()>) {
    assert!(result.is_ok(), "{result:?}");
}

#[gpui_kit::test]
fn test_open_keeps_the_query_and_copies_it_for_the_year(cx: &mut TestAppContext) {
    check(&open_keeps_the_query_and_copies_it_for_the_year(cx));
}

#[gpui_kit::test]
fn test_open_says_what_is_wrong_with_a_file(cx: &mut TestAppContext) {
    check(&open_says_what_is_wrong_with_a_file(cx));
}

#[gpui_kit::test]
fn test_review_confirms_ticks_and_saves_a_copy(cx: &mut TestAppContext) {
    check(&review_confirms_ticks_and_saves_a_copy(cx));
}

#[gpui_kit::test]
fn test_review_remembers_decisions(cx: &mut TestAppContext) {
    check(&review_remembers_decisions(cx));
}

#[gpui_kit::test]
fn test_review_changes_the_quarter(cx: &mut TestAppContext) {
    check(&review_changes_the_quarter(cx));
}

#[gpui_kit::test]
fn test_reports_are_confirmed_filled_and_remembered(cx: &mut TestAppContext) {
    check(&reports_are_confirmed_filled_and_remembered(cx));
}

#[gpui_kit::test]
fn test_reports_let_the_user_choose_the_vat_column(cx: &mut TestAppContext) {
    check(&reports_let_the_user_choose_the_vat_column(cx));
}

#[gpui_kit::test]
fn test_reports_and_autoshipments_share_a_review(cx: &mut TestAppContext) {
    check(&reports_and_autoshipments_share_a_review(cx));
}

#[gpui_kit::test]
fn test_check_accepts_a_finding_until_it_gets_worse(cx: &mut TestAppContext) {
    check(&check_accepts_a_finding_until_it_gets_worse(cx));
}

#[gpui_kit::test]
fn test_check_says_why_a_workbook_is_refused(cx: &mut TestAppContext) {
    check(&check_says_why_a_workbook_is_refused(cx));
}

#[gpui_kit::test]
fn test_check_asks_once_about_a_high_discount(cx: &mut TestAppContext) {
    check(&check_asks_once_about_a_high_discount(cx));
}

#[gpui_kit::test]
fn test_changes_compare_with_the_last_copy(cx: &mut TestAppContext) {
    check(&changes_compare_with_the_last_copy(cx));
}

#[gpui_kit::test]
fn test_check_remembers_source_files(cx: &mut TestAppContext) {
    check(&check_remembers_source_files(cx));
}
