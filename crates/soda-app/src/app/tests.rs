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
        test_support::{TempDir, workbook},
    },
    session::{State, Tab},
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
        let today = Quarter::new(2026, 3).context("Q3")?;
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
            Screen::Open => bail!("still choosing files"),
        })
    }

    fn states(&mut self) -> Result<Vec<State>> {
        let review = self.review()?;
        Ok(self.cx.update(|cx| {
            let lines = review.read(cx).session(cx).lines();
            lines.iter().map(|line| line.state).collect()
        }))
    }

    fn select(&mut self, index: usize) -> Result<()> {
        let review = self.review()?;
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
    let review = app.review()?;
    assert_eq!(app.cx.update(|cx| review.read(cx).tab(cx)), Tab::Differs);
    app.click(("review-tick", 1_usize))?;
    let target = app.dir.path().join("filled.xlsx");
    app.click("review-save")?;
    let chosen = target.clone();
    app.cx.simulate_new_path_selection(|_| Some(chosen));
    app.cx.run_until_parked();
    assert!(app.shows("review-saved")?);
    let filled = Book::open(std::fs::read(&target)?)?;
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
