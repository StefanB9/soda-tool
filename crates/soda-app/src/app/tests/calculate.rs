//! The calculate page in the window.

use super::*;
use crate::calculating::test_support::calculation_book;

impl Harness<'_> {
    /// Calculates a workbook with these conditions and Excel's values.
    fn calculate(&mut self, conditions: &[(&str, &str)]) -> Result<()> {
        let book = calculation_book(conditions)?;
        let book = self.dir.file("calculate.xlsx", &book)?;
        self.choose("open-workbook", book)?;
        self.click("open-calculate")
    }

    /// Selects the condition shown at a place of the list.
    fn select_condition(&mut self, place: usize) -> Result<()> {
        let page = self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Calculate(page, _) => Ok(page.clone()),
            _ => bail!("not on the calculate page"),
        })?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| {
                let index = page.at(place, cx).context("no such line")?;
                page.select(index, window, cx);
                anyhow::Ok(())
            })
        })??;
        self.cx.run_until_parked();
        Ok(())
    }
}

fn calculate_accepts_a_difference_until_it_grows(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("calculate", cx)?;
    app.calculate(&[("W-1", "20"), ("W-2", "25")])?;
    assert!(!app.shows("calculate-empty")?, "W-2 differs");
    app.click(("calculate-tab", 1_usize))?;
    assert!(app.shows("calculate-empty")?, "everything is clear");
    app.click(("calculate-tab", 3_usize))?;
    assert!(!app.shows("calculate-empty")?, "W-1 agrees");
    app.select_condition(0)?;
    assert!(app.shows("calculate-steps")?);
    assert!(!app.shows("accept-reason")?, "nothing to accept");
    app.click(("calculate-tab", 0_usize))?;
    assert!(!app.shows("calculate-steps")?, "another list");
    app.select_condition(0)?;
    app.click("accept-reason")?;
    app.type_text("agreed by mail")?;
    app.click("accept-save")?;
    assert!(app.shows("calculate-empty")?, "it is accepted");
    app.click("calculate-back")?;
    app.calculate(&[("W-1", "20"), ("W-2", "24")])?;
    assert!(app.shows("calculate-empty")?, "still accepted");
    app.click(("calculate-tab", 2_usize))?;
    app.select_condition(0)?;
    app.click("accept-undo")?;
    assert!(app.shows("calculate-empty")?, "taken back");
    app.click(("calculate-tab", 0_usize))?;
    app.select_condition(0)?;
    app.click("accept-reason")?;
    app.type_text("agreed")?;
    app.click("accept-save")?;
    app.click("calculate-back")?;
    app.calculate(&[("W-1", "20"), ("W-2", "30")])?;
    app.select_condition(0)?;
    assert!(app.shows("accept-returned")?, "it grew");
    Ok(())
}

fn calculate_says_why_a_workbook_is_refused(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("refused-calculation", cx)?;
    let book = app.dir.file("book.xlsx", &report_book()?)?;
    app.choose("open-workbook", book)?;
    app.click("open-calculate")?;
    assert!(app.shows("open-error")?);
    Ok(())
}

#[gpui_kit::test]
fn test_calculate_accepts_a_difference_until_it_grows(cx: &mut TestAppContext) {
    check(&calculate_accepts_a_difference_until_it_grows(cx));
}

#[gpui_kit::test]
fn test_calculate_says_why_a_workbook_is_refused(cx: &mut TestAppContext) {
    check(&calculate_says_why_a_workbook_is_refused(cx));
}
