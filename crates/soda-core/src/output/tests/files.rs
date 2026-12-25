use std::collections::BTreeSet;

use anyhow::{Context, Result};

use super::{
    super::*,
    book, cents, items as open_items, line,
    past::{PRICE_HEAD, price_file, service_file},
    quarter,
};

fn codes() -> ServiceCodes {
    ServiceCodes {
        reasons: Reasons {
            percent: "R0".to_owned(),
            fixed: "R1".to_owned(),
        },
        language: "XX".to_owned(),
    }
}

fn text(text: &str) -> OutputCell {
    OutputCell::Text(text.to_owned())
}

fn number(cents_of: i64) -> OutputCell {
    OutputCell::Number(cents(cents_of))
}

#[test]
fn test_price_sheet_has_a_line_per_account() -> Result<()> {
    let book = book(&[line(&[
        ("DE Imports PV Share", "0.333333"),
        ("DE Local PV Share", "0.666667"),
    ])])?;
    let items = open_items(&book, quarter(3)?, &[], &BTreeSet::default());
    let sheet = price_sheet(
        &book,
        &price_file()?.layout,
        &items.iter().collect::<Vec<_>>(),
    )?;
    assert_eq!(sheet.name, "Final");
    let [head, first, second] = sheet.rows.as_slice() else {
        anyhow::bail!("not two lines: {sheet:?}");
    };
    assert_eq!(head.as_slice(), PRICE_HEAD.map(text));
    let expected = [
        OutputCell::Number(10_000.into()),
        OutputCell::Number(7.into()),
        OutputCell::Empty,
        text("W-1/26Q3"),
        OutputCell::Number(77.into()),
        text("Acme Ltd."),
        OutputCell::Number(10.into()),
        text("Bonus"),
        number(200),
        OutputCell::Empty,
        OutputCell::Number(1000.into()),
        OutputCell::Number(rust_decimal::Decimal::new(333_333, 4)),
        number(33_333),
        number(667),
        text("quarterly"),
        text("EUR"),
        text("0107202630092026"),
        OutputCell::Empty,
    ];
    assert_eq!(first.as_slice(), expected);
    assert_eq!(second.first(), Some(&OutputCell::Number(10_001.into())));
    assert_eq!(second.get(13), Some(&number(1333)));
    Ok(())
}

#[test]
fn test_service_sheets_show_a_percentage_or_an_amount() -> Result<()> {
    let service = ("Considered as…", "Service");
    let book = book(&[
        line(&[service, ("Different Invoice Recipient", "88")]),
        line(&[
            service,
            ("Condition ID", "W-2"),
            ("reached Level in %", ""),
            ("reached Level in currency", "80"),
        ]),
        // The percentage alone does not give Excel's amount.
        line(&[
            service,
            ("Condition ID", "W-3"),
            ("To be invoiced Q3 (curr.)", "19"),
        ]),
    ])?;
    let mut items = open_items(&book, quarter(3)?, &[], &BTreeSet::default());
    if let Some(Progress::Open(billing)) = items.get_mut(1).map(|item| &mut item.state) {
        billing.replaces = true;
    }
    let layout = service_file()?.layout;
    let [sheet, about] =
        service_sheets(&book, &layout, &codes(), &items.iter().collect::<Vec<_>>())?;
    assert_eq!(sheet.rows.len(), 6, "three rows of headers");
    let first = sheet.rows.get(3).context("no line")?;
    let day = |day| OutputCell::Day(day);
    let expected = [
        OutputCell::Number(88.into()),
        OutputCell::Number(88.into()),
        text("W-1/26Q3"),
        OutputCell::Empty,
        text("R0"),
        text("EUR"),
        OutputCell::Number(1000.into()),
        number(200),
        OutputCell::Empty,
        day(20_635),
        day(20_726),
        OutputCell::Empty,
    ];
    assert_eq!(first.as_slice(), expected);
    let amounts: Vec<_> = sheet
        .rows
        .iter()
        .skip(4)
        .map(|row| row[4..9].to_vec())
        .collect();
    let fixed = |cents| {
        vec![
            text("R1"),
            text("EUR"),
            OutputCell::Empty,
            OutputCell::Empty,
            number(cents),
        ]
    };
    assert_eq!(amounts, [fixed(2000), fixed(1900)]);
    assert_eq!(
        sheet.rows.get(4).and_then(|row| row.last()),
        Some(&text("Cancel Old"))
    );
    assert_eq!(about.name, "description");
    let ids: Vec<_> = about.rows.iter().map(|row| row[3].clone()).collect();
    assert_eq!(
        ids,
        [text("W-1/26Q3"), text("W-3/26Q3")],
        "a corrected one has it already"
    );
    let first = [
        text("XX"),
        OutputCell::Number(10.into()),
        OutputCell::Number(88.into()),
    ];
    assert_eq!(
        about.rows.first().and_then(|row| row.get(..3)),
        Some(first.as_slice())
    );
    Ok(())
}

#[test]
fn test_upload_rows_match_the_price_sheet() -> Result<()> {
    let book = book(&[line(&[])])?;
    let items = open_items(&book, quarter(3)?, &[], &BTreeSet::default());
    let rows = upload_rows(&book, &items.iter().collect::<Vec<_>>());
    let first = rows.first().context("no line")?;
    let expected = [
        OutputCell::Number(7.into()),
        text("W-1/26Q3"),
        OutputCell::Number(77.into()),
        OutputCell::Number(10.into()),
        text("Bonus"),
        text("2.00"),
        OutputCell::Empty,
        text("1,000.00"),
        text("40.0000"),
        text("400.00"),
        text("8.00"),
        text("quarterly"),
        text("Credit Note"),
        text("EUR"),
        text("0107202630092026"),
    ];
    assert_eq!(first.as_slice(), expected);
    assert_eq!(rows.len(), 2);
    Ok(())
}

#[test]
fn test_layout_names_a_missing_column() -> Result<()> {
    let book = book(&[line(&[])])?;
    let mut layout = price_file()?.layout;
    if let Some(cell) = layout.head.first_mut().and_then(|row| row.first_mut()) {
        cell.clear();
    }
    let error = price_sheet(&book, &layout, &[]).err();
    assert_eq!(
        error,
        Some(crate::CoreError::NoColumn("Scenario".to_owned()))
    );
    Ok(())
}
