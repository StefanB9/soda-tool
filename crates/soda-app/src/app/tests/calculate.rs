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

    /// Changes the calculate page.
    fn on_page(
        &mut self,
        change: impl FnOnce(&mut CalculatePage, &mut Window, &mut Context<CalculatePage>) -> Result<()>,
    ) -> Result<()> {
        let page = self.cx.update(|cx| match &self.soda.read(cx).screen {
            Screen::Calculate(page, _) => Ok(page.clone()),
            _ => bail!("not on the calculate page"),
        })?;
        self.cx.update_window(self.window, |_, window, cx| {
            page.update(cx, |page, cx| change(page, window, cx))
        })??;
        self.cx.run_until_parked();
        Ok(())
    }

    /// Selects the condition shown at a place of the list.
    fn select_condition(&mut self, place: usize) -> Result<()> {
        self.on_page(|page, window, cx| {
            let index = page.at(place, cx).context("no such line")?;
            page.select(index, window, cx);
            Ok(())
        })
    }

    /// Selects a line of the groups and maximums.
    fn select_agreed(&mut self, place: usize) -> Result<()> {
        self.on_page(|page, window, cx| {
            page.select_agreed(place, window, cx);
            Ok(())
        })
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

fn calculate_records_a_shared_maximum(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("maximum", cx)?;
    app.calculate(&[("W-1", "20"), ("W-2", "20")])?;
    assert!(app.shows("calculate-empty")?, "both agree");
    app.click("calculate-agreed")?;
    app.click("agreed-add-maximum")?;
    app.click("agreed-conditions")?;
    app.type_text("W-1, W-2")?;
    app.click("agreed-amounts")?;
    app.type_text("0")?;
    app.click("agreed-save")?;
    assert!(app.shows("agreed-problem")?, "0 is no maximum");
    app.click("agreed-amounts")?;
    app.type_text("30")?;
    // The text is now "030".
    app.click("agreed-save")?;
    assert!(!app.shows("agreed-problem")?);
    app.click(("calculate-tab", 0_usize))?;
    assert!(!app.shows("calculate-empty")?, "20 and 20 are more than 30");
    app.click("calculate-back")?;
    app.calculate(&[("W-1", "20"), ("W-2", "10")])?;
    // The amounts to be invoiced still differ.
    app.select_condition(0)?;
    assert!(app.shows("calculate-steps")?);
    app.click("calculate-agreed")?;
    app.select_agreed(0)?;
    assert!(app.shows("agreed-preview")?);
    app.click("agreed-remove")?;
    assert!(!app.shows("agreed-remove")?, "nothing is selected");
    app.click("calculate-back")?;
    app.calculate(&[("W-1", "20"), ("W-2", "20")])?;
    assert!(app.shows("calculate-empty")?, "it is forgotten");
    Ok(())
}

fn calculate_takes_over_what_another_year_had(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("other-year", cx)?;
    let maximum = |members: &[&str], amount: i64| soda_core::Maximum {
        members: members.iter().map(ToString::to_string).collect(),
        currency: "EUR".to_owned(),
        amount: amount.into(),
    };
    {
        let store = app.cx.update(|cx| app.soda.read(cx).store().clone());
        let mut store = store.borrow_mut();
        store.save_maximum(2024, None, &maximum(&["W-1", "W-2"], 30))?;
        store.save_maximum(2024, None, &maximum(&["W-1", "W-9"], 5))?;
    }
    app.calculate(&[("W-1", "20"), ("W-2", "20")])?;
    assert!(
        app.shows("calculate-empty")?,
        "the maximum is another year's"
    );
    assert!(app.shows("calculate-offers")?);
    app.click("calculate-show-offers")?;
    assert!(app.shows("agreed-offers")?);
    app.click("agreed-take")?;
    assert!(
        app.shows("agreed-offers")?,
        "the one with W-9 was not ticked"
    );
    app.click(("agreed-offer", 0_usize))?;
    app.click("agreed-refuse")?;
    assert!(!app.shows("agreed-offers")?);
    app.click(("calculate-tab", 0_usize))?;
    assert!(!app.shows("calculate-offers")?);
    assert!(!app.shows("calculate-empty")?, "20 and 20 are more than 30");
    Ok(())
}

#[gpui_kit::test]
fn test_calculate_takes_over_what_another_year_had(cx: &mut TestAppContext) {
    check(&calculate_takes_over_what_another_year_had(cx));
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

#[gpui_kit::test]
fn test_calculate_records_a_shared_maximum(cx: &mut TestAppContext) {
    check(&calculate_records_a_shared_maximum(cx));
}
