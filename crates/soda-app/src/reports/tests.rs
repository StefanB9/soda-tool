use anyhow::{Context, Result};
use soda_core::{Country, ReportedVat};

use super::*;
use crate::book::{
    Book, read_report,
    test_support::{report_book, report_file},
};

fn review(extra: &str, choices: SupplierChoices) -> Result<ReportReview> {
    let sheets = Book::open(report_book()?)?.supplier_sheets()?;
    let file = ReportFile {
        name: "bolt.xlsx".to_owned(),
        report: read_report(report_file(extra)?)?,
    };
    let quarter = Quarter::new(2026, 3).context("Q3")?;
    Ok(ReportReview::new(sheets, vec![file], choices, quarter))
}

/// The description and state of every entry.
fn entries(review: &ReportReview) -> Vec<(&str, EntryState)> {
    review
        .entries()
        .iter()
        .map(|entry| (entry.description.as_str(), entry.state))
        .collect()
}

#[test]
fn test_reports_start_with_suggestions_only() -> Result<()> {
    let review = review("", SupplierChoices::default())?;
    assert_eq!(review.supplier(0), Some("4"));
    assert_eq!(review.row_name(0, "DRY"), Some("Dry"));
    assert_eq!(review.row_name(0, "WET"), Some("Wet"));
    assert!(
        !review.rates_count(0),
        "0% does not explain charged figures"
    );
    assert!(!review.is_confirmed(0));
    assert_eq!(
        entries(&review),
        [
            ("Check where the report belongs", EntryState::Unconfirmed),
            ("Dry", EntryState::Waiting),
            ("Wet", EntryState::Differs),
        ]
    );
    assert_eq!(review.supported(), [0]);
    assert_eq!(review.figures(), []);
    assert_eq!(review.choices(), &SupplierChoices::default());
    Ok(())
}

#[test]
fn test_reports_fill_empty_cells_once_confirmed() -> Result<()> {
    let mut review = review("", SupplierChoices::default())?;
    review.confirm(0);
    assert!(review.is_confirmed(0));
    assert_eq!(
        entries(&review),
        [("Dry", EntryState::Ready), ("Wet", EntryState::Differs)]
    );
    let dry = (8, 14, NewFigure::Number(30.into()));
    assert_eq!(review.figures(), std::slice::from_ref(&dry));
    review.tick(1, true);
    let wet = (9, 14, NewFigure::Number(3.into()));
    assert_eq!(review.figures(), [dry, wet]);
    review.tick(0, false);
    assert_eq!(review.figures().len(), 1);
    assert_eq!(
        review.entries().first().and_then(|entry| entry.change),
        Some((-50).into())
    );
    let saved = review.choices().clone();
    assert!(super::tests::review("", saved)?.is_confirmed(0));
    Ok(())
}

#[test]
fn test_reports_wait_for_an_unknown_product_group() -> Result<()> {
    let mut review = review("NEW", SupplierChoices::default())?;
    assert_eq!(review.supported(), [0_usize; 0], "NEW has no place");
    review.confirm(0);
    assert!(!review.is_confirmed(0));
    assert!(
        entries(&review).contains(&(
            "Choose the row for the product group \"NEW\"",
            EntryState::Open
        )),
        "{:?}",
        entries(&review)
    );
    review.tick(2, true);
    assert_eq!(review.figures(), []);
    review.set_row(0, "NEW", "Dry".to_owned());
    review.confirm(0);
    let figures = review.figures();
    assert_eq!(figures, [(8, 14, NewFigure::Number(35.into()))]);
    Ok(())
}

#[test]
fn test_reports_follow_the_users_choices() -> Result<()> {
    let mut review = review("", SupplierChoices::default())?;
    review.confirm(0);
    let key = VatKey {
        supplier_id: "4".to_owned(),
        name: "Dry".to_owned(),
        country: Country::Pl,
        reported: ReportedVat::Unknown,
    };
    review.set_vat(key.clone(), Vat::new(8.into(), false));
    let column = |review: &ReportReview| review.figures().first().map(|figure| figure.1);
    assert_eq!(column(&review), Some(13));
    review.set_vat(key, None);
    assert_eq!(column(&review), Some(14));
    review.set_supplier(0, "4".to_owned());
    assert!(!review.is_confirmed(0), "the groups are checked again");
    assert_eq!(review.row_name(0, "DRY"), Some("Dry"));
    review.set_rates_count(0, true);
    assert!(review.rates_count(0));
    Ok(())
}

#[test]
fn test_reports_compare_another_quarter() -> Result<()> {
    let mut review = review("", SupplierChoices::default())?;
    review.confirm(0);
    assert!(!review.split_mismatch());
    review.set_quarter(Quarter::new(2026, 2).context("Q2")?);
    assert!(review.split_mismatch());
    assert_eq!(
        entries(&review),
        [("Dry", EntryState::Same), ("Wet", EntryState::Same)]
    );
    Ok(())
}

#[test]
fn test_reports_do_not_tick_an_unfinished_quarter() -> Result<()> {
    let mut review = review("", SupplierChoices::default())?;
    review
        .files
        .iter_mut()
        .for_each(|file| file.report.lines.retain(|line| line.month != 9));
    review.confirm(0);
    assert_eq!(
        entries(&review),
        [
            ("The report has nothing for Sep", EntryState::Open),
            ("Dry", EntryState::Ready),
            ("Wet", EntryState::Differs),
        ]
    );
    assert_eq!(review.figures(), []);
    review.tick(1, true);
    assert_eq!(review.figures(), [(8, 14, NewFigure::Number(20.into()))]);
    Ok(())
}

#[test]
fn test_reports_ask_for_an_unknown_supplier() -> Result<()> {
    let mut review = review("", SupplierChoices::default())?;
    review.sheets.rows.clear();
    let choices = review.choices.clone();
    let review = ReportReview::new(review.sheets, review.files, choices, review.quarter);
    assert_eq!(
        entries(&review),
        [("Choose the supplier of this report", EntryState::NoSupplier)]
    );
    assert_eq!(
        review
            .entries()
            .first()
            .map(|entry| entry.supplier.as_str()),
        Some("bolt.xlsx")
    );
    Ok(())
}

#[test]
fn test_reports_are_listed_by_state_and_search() -> Result<()> {
    let mut review = review("", SupplierChoices::default())?;
    review.confirm(0);
    assert_eq!(review.shown(Tab::ToDo, ""), [0_usize; 0]);
    assert_eq!(review.shown(Tab::Ready, ""), [0]);
    assert_eq!(review.shown(Tab::Differs, ""), [1]);
    assert_eq!(review.shown(Tab::All, "WET"), [1]);
    assert_eq!(review.shown(Tab::All, "bolt pl"), [0, 1]);
    assert_eq!(review.shown(Tab::All, "zzz"), [0_usize; 0]);
    Ok(())
}
