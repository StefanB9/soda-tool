//! The outputs page in the window.

use std::fs;

use super::*;
use crate::{
    calculating::test_support::output_book, outputs::tests::past_files, outputs_page::OutputsPage,
};

impl Harness<'_> {
    /// Opens the outputs of a workbook with these conditions.
    fn outputs(&mut self, conditions: &[[&str; 4]]) -> Result<()> {
        let book = self.dir.file("outputs.xlsx", &output_book(conditions)?)?;
        self.choose("open-workbook", book)?;
        self.click("open-outputs")
    }

    /// Changes the outputs page.
    fn on_outputs(
        &mut self,
        change: impl FnOnce(&mut OutputsPage, &mut Window, &mut Context<OutputsPage>),
    ) -> Result<()> {
        let page = self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Outputs(page, _) => Ok(page.clone()),
            _ => bail!("not on the outputs page"),
        })?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| change(page, window, cx));
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    /// Chooses several files at once.
    fn choose_all(&mut self, id: &'static str, paths: Vec<PathBuf>) -> Result<()> {
        self.click(id)?;
        self.cx.simulate_path_prompt_response(|_| Some(paths));
        self.cx.run_until_parked();
        Ok(())
    }

    fn output_folder(&self) -> Result<PathBuf> {
        let folder = self.dir.path().join("out");
        fs::create_dir_all(&folder)?;
        Ok(folder)
    }
}

fn outputs_writes_files_once(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("write-outputs", cx)?;
    app.outputs(&[["W-1", "", "6", ""], ["W-3", "Service", "6", ""]])?;
    app.click("outputs-write")?;
    assert!(app.shows("outputs-error")?, "no layout is known");
    app.click("outputs-files")?;
    let past = past_files(&app.dir)?;
    app.choose_all("outputs-load", past.clone())?;
    assert!(!app.shows("outputs-error")?);
    app.choose_all("outputs-load", past)?;
    assert!(app.shows("outputs-error")?, "they are known already");
    for (id, code) in [("outputs-percent", "R0"), ("outputs-fixed", "R1")] {
        app.click(id)?;
        app.type_text(code)?;
    }
    app.click("outputs-save-codes")?;
    assert!(!app.shows("outputs-error")?);
    let folder = app.output_folder()?;
    app.choose_all("outputs-write", vec![folder.clone()])?;
    assert!(app.shows("outputs-written")?);
    assert_eq!(fs::read_dir(&folder)?.count(), 3);
    app.click(("outputs-tab", 0_usize))?;
    assert!(app.shows("outputs-empty")?, "nothing is offered again");
    app.click("outputs-back")?;
    app.click("open-outputs")?;
    assert!(app.shows("outputs-empty")?, "the database knows");
    app.click("outputs-files")?;
    // The first two are the older files.
    app.on_outputs(|page, _, cx| {
        let ids: Vec<_> = page.files(cx).iter().map(|file| file.id).collect();
        for id in ids.into_iter().skip(2) {
            page.use_file(id, false, cx);
        }
    })?;
    app.click(("outputs-tab", 0_usize))?;
    assert!(!app.shows("outputs-empty")?, "it never went to accounting");
    Ok(())
}

fn outputs_keep_the_button_in_the_window(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("narrow-outputs", cx)?;
    app.outputs(&[["W-1", "", "6", ""], ["W-3", "Service", "6", ""]])?;
    // The totals need more than one line now.
    let width = px(620.);
    app.cx
        .simulate_window_resize(app.window, size(width, px(800.)));
    app.cx.run_until_parked();
    let right = app.cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        let button = window.try_find("outputs-write")?;
        Some(button.bounds().right())
    })?;
    let right = right.context("no button")?;
    assert!(right <= width, "the button ends at {right:?}");
    Ok(())
}

#[gpui_kit::test]
fn test_outputs_keep_the_button_in_the_window(cx: &mut TestAppContext) {
    check(&outputs_keep_the_button_in_the_window(cx));
}

fn outputs_ticks_and_explains(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("tick-outputs", cx)?;
    app.outputs(&[["W-1", "", "6", ""], ["W-4", "", "7", ""]])?;
    app.on_outputs(|page, window, cx| page.select(0, window, cx))?;
    assert!(!app.shows("outputs-split")?, "Q1 is invoiced");
    app.on_outputs(|page, window, cx| page.select(2, window, cx))?;
    assert!(app.shows("outputs-split")?);
    assert!(app.shows(("outputs-total", 0_usize))?);
    app.click("outputs-supplier-off")?;
    assert!(!app.shows(("outputs-total", 0_usize))?, "Acme waits");
    app.click("outputs-supplier-on")?;
    assert!(app.shows(("outputs-total", 0_usize))?);
    app.click(("outputs-tab", 2_usize))?;
    assert!(!app.shows("outputs-empty")?, "W-4 is held back");
    app.click("outputs-search")?;
    app.type_text("w-1")?;
    assert!(app.shows("outputs-empty")?);
    Ok(())
}

fn outputs_says_why_a_workbook_is_refused(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("refused-outputs", cx)?;
    let book = app.dir.file("book.xlsx", &report_book()?)?;
    app.choose("open-workbook", book)?;
    app.click("open-outputs")?;
    assert!(app.shows("open-error")?);
    Ok(())
}

fn outputs_need_a_reason_for_a_correction(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("correct-outputs", cx)?;
    app.outputs(&[["W-2", "Service", "6", "5"]])?;
    app.click(("outputs-tab", 1_usize))?;
    // After Q1 and Q2.
    app.on_outputs(|page, window, cx| page.select(2, window, cx))?;
    assert!(!app.shows(("outputs-total", 0_usize))?);
    app.click("outputs-reason")?;
    app.type_text("wrong base")?;
    app.click("outputs-correct")?;
    assert!(app.shows(("outputs-total", 0_usize))?, "it is ticked");
    app.click("outputs-corrections")?;
    assert!(app.shows("corrections-empty")?, "no file bills it yet");
    app.click("outputs-files")?;
    let past = past_files(&app.dir)?;
    app.choose_all("outputs-load", past)?;
    for (id, code) in [("outputs-percent", "R0"), ("outputs-fixed", "R1")] {
        app.click(id)?;
        app.type_text(code)?;
    }
    app.click("outputs-save-codes")?;
    let folder = app.output_folder()?;
    app.choose_all("outputs-write", vec![folder])?;
    assert!(app.shows("outputs-written")?);
    app.click("outputs-corrections")?;
    assert!(!app.shows("corrections-empty")?, "it is listed");
    app.click("outputs-search")?;
    app.type_text("something else")?;
    assert!(app.shows("corrections-empty")?);
    Ok(())
}

#[gpui_kit::test]
fn test_outputs_need_a_reason_for_a_correction(cx: &mut TestAppContext) {
    check(&outputs_need_a_reason_for_a_correction(cx));
}

#[gpui_kit::test]
fn test_outputs_writes_files_once(cx: &mut TestAppContext) {
    check(&outputs_writes_files_once(cx));
}

#[gpui_kit::test]
fn test_outputs_ticks_and_explains(cx: &mut TestAppContext) {
    check(&outputs_ticks_and_explains(cx));
}

#[gpui_kit::test]
fn test_outputs_says_why_a_workbook_is_refused(cx: &mut TestAppContext) {
    check(&outputs_says_why_a_workbook_is_refused(cx));
}
