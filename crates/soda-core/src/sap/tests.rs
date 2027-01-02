//! Tests of the postings.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use proptest::prelude::*;

use super::*;
use crate::{
    layout::test_support::Cells,
    output::{
        Billed, items,
        tests::{book, line},
    },
};

const HEAD: [&str; 7] = [
    "Document Header Text",
    "Posting Date",
    "Amount in Doc. Curr.",
    "Document Currency",
    "Amount in Local Currency",
    "Local Currency",
    "G/L Account",
];

fn number(text: &str) -> Decimal {
    text.parse().unwrap_or_default()
}

fn quarter(number: u8) -> Result<Quarter> {
    Quarter::new(2026, number).context("a valid quarter")
}

/// The days of some postings, as Excel counts them.
const FEB: &str = "46054";
const SEP: &str = "46295";
const OCT: &str = "46296";

fn postings(rows: &[[&str; 7]]) -> Result<Postings, CoreError> {
    let mut all: Vec<&[&str]> = vec![&HEAD];
    all.extend(rows.iter().map(<[&str; 7]>::as_slice));
    Postings::read(&Cells::new(1, &all))
}

fn euros(text: &'static str, day: &'static str, amount: &'static str) -> [&'static str; 7] {
    [text, day, amount, "EUR", amount, "EUR", "7"]
}

fn link(from: &str, to: &str, number: u8) -> Result<SplitLink> {
    Ok(SplitLink {
        from: from.to_owned(),
        quarter: quarter(number)?,
        to: to.to_owned(),
        note: "Split".to_owned(),
    })
}

/// The invoiced amounts of the first condition.
fn invoiced(book: &OutputBook) -> Result<[Decimal; 4]> {
    Ok(book.conditions.first().context("no condition")?.invoiced)
}

#[test]
fn test_postings_add_up_by_condition_quarter_and_currency() -> Result<()> {
    let read = postings(&[
        euros("W-1/26Q3", OCT, "-100"),
        euros("W-1/26Q3 ", SEP, "30.5"),
        ["W-1/26Q3", OCT, "-10", "GBP", "-12", "EUR", "7"],
        euros("W-1/25Q4", FEB, "-5"),
        ["", "", "", "", "", "", ""],
    ])?;
    let found: Vec<_> = read
        .sums()
        .iter()
        .map(|one| {
            (
                one.quarter.year(),
                one.currency.clone(),
                one.amount,
                one.euros,
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (2025, "EUR".to_owned(), number("5"), number("5")),
            (2026, "EUR".to_owned(), number("69.5"), number("69.5")),
            (2026, "GBP".to_owned(), number("10"), number("12")),
        ]
    );
    // 46296 is 1 October 2026.
    assert_eq!(crate::date(read.last_day), Some((2026, 10, 1)));
    Ok(())
}

#[test]
fn test_postings_until_leave_out_later_invoices() -> Result<()> {
    let read = postings(&[
        euros("W-1/26Q2", SEP, "-100"),
        euros("W-1/26Q2", OCT, "20"),
        euros("W-2/26Q3", OCT, "-7"),
        euros("Bonus Q3", OCT, "-3"),
    ])?;
    let cut_off = CutOff::new(20_726, &read);
    assert_eq!(crate::date(cut_off.day), Some((2026, 9, 30)));
    assert!(!cut_off.is_short());
    assert!(CutOff::new(20_728, &read).is_short());
    let known = read.until(cut_off.day);
    let found: Vec<_> = known.sums().iter().map(|one| one.euros).collect();
    assert_eq!(found, [number("100")]);
    assert_eq!(known.booked, read.booked, "accounting's stay comparable");
    let later = |number| -> Result<Vec<_>> {
        let found = read.later(cut_off.day, quarter(number)?);
        let texts = found.iter().map(|one| {
            let posting = one.posting;
            (posting.condition.clone(), posting.euros, one.is_correction)
        });
        Ok(texts.collect())
    };
    let correction = ("W-1".to_owned(), number("-20"), true);
    assert_eq!(later(2)?, std::slice::from_ref(&correction));
    assert_eq!(
        later(3)?,
        [correction, ("W-2".to_owned(), number("7"), false)]
    );
    Ok(())
}

#[test]
fn test_postings_lists_take_the_days_together() -> Result<()> {
    let read = postings(&[
        euros("W-9/26Q1", SEP, "-50"),
        euros("W-9/26Q1", OCT, "50"),
        euros("W-8/26Q1", SEP, "-50"),
        euros("W-8/26Q1", OCT, "-50"),
    ])?;
    let found = read.without_condition(&book(&[line(&[])])?, &[]);
    let found: Vec<_> = found
        .iter()
        .map(|one| (one.condition.as_str(), one.euros))
        .collect();
    assert_eq!(found, [("W-8", number("100"))], "the other one is reversed");
    Ok(())
}

#[test]
fn test_postings_collect_every_number_a_text_names() -> Result<()> {
    let mut read = postings(&[
        euros("WKZ-9012/26Q3", OCT, "-1"),
        euros("Acme WKZ-9013/24Q3 and BON-999", "45000", "0"),
        euros("WKZ 2026", OCT, "-1"),
        euros("WKZ-20261", OCT, "-1"),
    ])?;
    let numbers: Vec<_> = read.numbers.iter().map(String::as_str).collect();
    assert_eq!(numbers, ["BON-0999", "WKZ-9012", "WKZ-9013"]);
    read.add_numbers("<s v=\"BON-9001/21Q3\"/><s v=\"WKZ-9012/21Q3\"/>");
    assert_eq!(read.numbers.len(), 4);
    Ok(())
}

#[test]
fn test_postings_tell_accruals_and_loose_ones_apart() -> Result<()> {
    let read = postings(&[
        euros("Bonus Q3", SEP, "-100"),
        euros("Bonus Q3", OCT, "100"),
        euros("Bonus Q3", OCT, "-80"),
        // Posted in the first quarter, so it is about the year before.
        euros("Bonus Q4", FEB, "40"),
        euros("Bonus WRONG", OCT, "-7"),
        euros("Bonus Q5", OCT, "-1"),
        euros("Bonus Q5", OCT, "1"),
        // Nobody needs those of the year before.
        euros("Bonus WRONG", "46000", "-3"),
        euros("", OCT, "-2"),
    ])?;
    let third: Vec<_> = read
        .accrued(quarter(3)?)
        .into_iter()
        .map(|(month, sum)| (month.number(), sum))
        .collect();
    assert_eq!(third, [(9, number("100")), (10, number("80"))]);
    let last = Quarter::new(2025, 4).context("a valid quarter")?;
    assert_eq!(read.accrued(last).len(), 1);
    let loose: Vec<_> = read
        .loose
        .iter()
        .map(|one| (one.text.as_str(), one.count, one.euros))
        .collect();
    assert_eq!(
        loose,
        [("", 1, number("2")), ("Bonus WRONG", 1, number("7"))]
    );
    Ok(())
}

#[test]
fn test_postings_refuse_what_they_cannot_read() {
    let bad = |row| postings(&[row]).err().map(|error| error.to_string());
    for (row, reason) in [
        (euros("W-1/26Q3", OCT, "x"), "no amount"),
        (euros("W-1/26Q3", "", "5"), "no posting date"),
        (
            ["W-1/26Q3", OCT, "5", "GBP", "6", "GBP", "7"],
            "a local currency other than EUR",
        ),
    ] {
        let expected = format!("row 2 of the SAP postings has {reason}");
        assert_eq!(bad(row), Some(expected));
    }
    let empty = postings(&[]).err();
    assert_eq!(empty, Some(CoreError::NoPostings));
    let other = Postings::read(&Cells::new(1, &[&["Row Labels"]]));
    assert!(matches!(other, Err(CoreError::NoColumn(_))), "{other:?}");
}

#[test]
fn test_book_takes_the_amounts_from_sap() -> Result<()> {
    let own = [
        line(&[
            ("Currency (manual)", "GBP"),
            ("Actually invoiced (curr.) Q1", "99"),
        ]),
        line(&[
            ("Condition ID", "W-2"),
            ("Actually invoiced (curr.) Q2", "8"),
        ]),
    ];
    let read = postings(&[
        ["W-1/26Q3", OCT, "-10", "GBP", "-12", "EUR", "7"],
        ["W-1/26Q3", OCT, "-6", "EUR", "-6", "EUR", "7"],
        euros("W-1/25Q3", FEB, "-50"),
        euros("W-9/26Q1", FEB, "-4"),
        // Left over from rounding.
        euros("W-8/26Q1", FEB, "-0.05"),
    ])?;
    let book = book(&own)?;
    let half = |_: &str| Some(number("0.5"));
    let known = book.with_invoiced(Some(&read), &[], half);
    let zero = Decimal::ZERO;
    // 6 euros are 3 pounds.
    assert_eq!(invoiced(&known)?, [zero, zero, number("13"), zero]);
    let foreign = read.in_other_currency(&known, &[]);
    let foreign: Vec<_> = foreign
        .iter()
        .map(|one| (one.condition.as_str(), one.currency.as_str(), one.amount))
        .collect();
    assert_eq!(foreign, [("W-1", "EUR", number("6"))]);
    let second = known.conditions.get(1).context("no second one")?;
    assert_eq!(second.invoiced, [zero; 4], "SAP counts, not the workbook");
    let strangers: Vec<_> = read
        .without_condition(&known, &[])
        .iter()
        .map(|one| one.condition.clone())
        .collect();
    assert_eq!(strangers, ["W-9"]);
    let linked = [link("W-9", "W-1", 1)?];
    assert_eq!(
        read.without_condition(&known, &linked),
        Vec::<SapInvoiced>::new()
    );
    let moved = book.with_invoiced(Some(&read), &linked, half);
    assert_eq!(invoiced(&moved)?, [number("2"), zero, number("13"), zero]);
    Ok(())
}

#[test]
fn test_split_link_moves_invoices_and_files() -> Result<()> {
    let own = [
        line(&[
            ("Actually invoiced (curr.) Q2", "70"),
            ("Actually invoiced (curr.) Q3", "20"),
        ]),
        line(&[
            ("Condition ID", "W-2"),
            // Each account of the invoice was rounded.
            ("To be invoiced Q2 (curr.)", "69.97"),
            ("To be invoiced Q3 (curr.)", "0"),
        ]),
        // Another supplier's amount says nothing.
        line(&[
            ("Condition ID", "W-3"),
            ("Supplier (manual)", "Bolt"),
            ("To be invoiced Q2 (curr.)", "70"),
        ]),
    ];
    let book = book(&own)?;
    let suggested = book.split_suggestions();
    let found: Vec<_> = suggested
        .iter()
        .map(|one| (one.from.as_str(), one.quarter.number(), one.to.as_str()))
        .collect();
    assert_eq!(found, [("W-1", 2, "W-2")]);
    let links = [link("W-1", "W-2", 2)?];
    let rate = |_: &str| None;
    let linked = book.with_invoiced(None, &links, rate);
    assert_eq!(linked.split_suggestions(), []);
    let zero = Decimal::ZERO;
    assert_eq!(invoiced(&linked)?, [zero, zero, number("20"), zero]);
    let done = items(&linked, quarter(2)?, &[], &BTreeSet::new());
    let done: Vec<_> = done.iter().filter(|item| item.condition < 2).collect();
    let [only] = done.as_slice() else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!(
        (only.condition, only.state.clone()),
        (1, crate::Progress::Done)
    );
    // A file that billed the old number counts for the new one, too.
    let billed = |id: &str, number| {
        Ok::<_, anyhow::Error>(Billed {
            condition: id.to_owned(),
            quarter: quarter(number)?,
            amount: Decimal::ONE,
            replaces: false,
            before: None,
            shares: Vec::new(),
        })
    };
    let mut files = vec![vec![billed("W-1", 2)?, billed("W-1", 3)?]];
    follow_links(&mut files, &links);
    assert_eq!(files, [[billed("W-2", 2)?, billed("W-1", 3)?]]);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_postings_lose_no_cent(rows in prop::collection::vec(
        (0_usize..5, -1_000_000_i64..1_000_000), 1..40,
    )) {
        let texts = ["W-1/26Q1", "W-1/26Q3", "W-2/25Q4", "Bonus Q3", "something else"];
        let amounts: Vec<String> =
            rows.iter().map(|(_, cents)| Decimal::new(*cents, 2).to_string()).collect();
        let cells: Vec<[&str; 7]> = rows
            .iter()
            .zip(&amounts)
            .map(|((text, _), amount)| {
                let text = texts.get(*text).copied().unwrap_or_default();
                [text, OCT, amount, "EUR", amount, "EUR", "7"]
            })
            .collect();
        let read = postings(&cells).map_err(|error| TestCaseError::fail(error.to_string()))?;
        let sum: Decimal = rows.iter().map(|(_, cents)| Decimal::new(*cents, 2)).sum();
        let found: Decimal = read.invoiced.iter().map(|one| one.euros)
            .chain(read.booked.iter().map(|one| one.euros))
            .chain(read.loose.iter().map(|one| one.euros))
            .sum();
        prop_assert_eq!(found, -sum);
    }

    #[test]
    fn test_cut_off_splits_the_invoices(rows in prop::collection::vec(
        (0_usize..3, 46_200_u32..46_300, -1_000_000_i64..1_000_000), 1..40,
    ), cut in 20_600_u32..20_750) {
        let texts = ["W-1/26Q1", "W-1/26Q4", "W-2/26Q2"];
        let own: Vec<(String, String)> = rows
            .iter()
            .map(|(_, day, cents)| (day.to_string(), Decimal::new(*cents, 2).to_string()))
            .collect();
        let cells: Vec<[&str; 7]> = rows
            .iter()
            .zip(&own)
            .map(|((text, ..), (day, amount))| {
                let text = texts.get(*text).copied().unwrap_or_default();
                [text, day, amount, "EUR", amount, "EUR", "7"]
            })
            .collect();
        let fail = |error: String| TestCaseError::fail(error);
        let read = postings(&cells).map_err(|error| fail(error.to_string()))?;
        let last = quarter(4).map_err(|error| fail(error.to_string()))?;
        let all: Decimal = read.invoiced.iter().map(|one| one.euros).sum();
        let known: Decimal = read.until(cut).invoiced.iter().map(|one| one.euros).sum();
        let later: Decimal = read.later(cut, last).iter().map(|one| one.posting.euros).sum();
        prop_assert_eq!(known + later, all);
    }
}
