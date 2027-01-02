//! Workbooks whose results are not up to date.

use super::*;
use crate::{
    book::test_support::marked,
    calculating::test_support::output_book,
    tickets::test_support::{ROWS, ticket_file},
};

const FILLED: &str = r#"fullCalcOnLoad="1""#;
const UNFINISHED: &str = r#"calcCompleted="0""#;

/// A workbook with another mark about the calculation.
fn with_mark(bytes: Vec<u8>, mark: &str) -> Result<Vec<u8>> {
    // The mark was taken away as Excel does it.
    let changed = soda_excel::Workbook::open(bytes)?.with_changes(&[])?;
    marked(changed, mark)
}

fn a_filled_copy_is_refused_until_excel_saved_it(cx: &mut TestAppContext) -> Result<()> {
    let pages = [
        "open-check",
        "open-calculate",
        "open-outputs",
        "open-accruals",
    ];
    let mut app = Harness::new("results-filled", cx)?;
    let book = check_book_with(&[], "0.02")?;
    let filled = app.dir.file("filled.xlsx", &with_mark(book, FILLED)?)?;
    for page in pages {
        // Another choice takes the message away.
        app.choose("open-workbook", filled.clone())?;
        assert!(!app.shows("open-error")?);
        app.click(page)?;
        assert!(app.shows("open-error")?, "{page}");
    }
    Ok(())
}

fn an_unfinished_calculation_is_named(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("results-unfinished", cx)?;
    let book = check_book_with(&[], "0.02")?;
    let unfinished = with_mark(book.clone(), UNFINISHED)?;
    let unfinished = app.dir.file("unfinished.xlsx", &unfinished)?;
    app.choose("open-workbook", unfinished)?;
    app.click("open-check")?;
    assert!(app.shows("app-notice")?);
    app.click("check-back")?;
    assert!(!app.shows("app-notice")?);
    let fine = app.dir.file("fine.xlsx", &book)?;
    app.choose("open-workbook", fine)?;
    app.click("open-check")?;
    assert!(app.shows("check-back")?);
    assert!(!app.shows("app-notice")?);
    app.click("check-back")?;
    let outputs = with_mark(output_book(&[])?, UNFINISHED)?;
    let outputs = app.dir.file("outputs.xlsx", &outputs)?;
    app.choose("open-workbook", outputs)?;
    app.click("open-calculate")?;
    assert!(app.shows("app-notice")?);
    Ok(())
}

fn tickets_of_a_filled_copy_write_no_file(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new("results-tickets", cx)?;
    for (mark, is_old) in [(FILLED, true), ("", false)] {
        let bytes = with_mark(ticket_file(&ROWS)?, mark)?;
        let book = app.dir.file("tickets.xlsx", &bytes)?;
        app.choose("open-workbook", book)?;
        app.click("open-tickets")?;
        assert_eq!(app.shows("app-notice")?, is_old);
        if is_old {
            app.track()?;
        }
        app.click("tickets-write")?;
        // A disabled button asks for no folder.
        assert_eq!(app.cx.did_prompt_for_paths(), !is_old);
        if !is_old {
            app.cx.simulate_path_prompt_response(|_| None);
        }
        app.cx.run_until_parked();
        app.click("tickets-back")?;
    }
    Ok(())
}

#[gpui_kit::test]
fn test_a_filled_copy_is_refused_until_excel_saved_it(cx: &mut TestAppContext) {
    check(&a_filled_copy_is_refused_until_excel_saved_it(cx));
}

#[gpui_kit::test]
fn test_an_unfinished_calculation_is_named(cx: &mut TestAppContext) {
    check(&an_unfinished_calculation_is_named(cx));
}

#[gpui_kit::test]
fn test_tickets_of_a_filled_copy_write_no_file(cx: &mut TestAppContext) {
    check(&tickets_of_a_filled_copy_write_no_file(cx));
}
