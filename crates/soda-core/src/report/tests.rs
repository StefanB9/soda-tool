use anyhow::{Context, Result};
use proptest::prelude::*;

use super::*;
use crate::layout::test_support::Cells;

fn line(group: &str, place: &str, month: u8, vat: ReportedVat, amount: &str) -> Result<ReportLine> {
    Ok(ReportLine {
        group: group.to_owned(),
        place: place.to_owned(),
        country: Country::from_name(place).or_else(|| Country::from_code(place)),
        month,
        vat,
        amount: amount.parse()?,
    })
}

fn read(cells: &Cells) -> Result<Report> {
    Report::read(cells)?.context("format not recognised")
}

/// Two months with two rates each, then a quarter total to be ignored.
fn turnover(total: &str) -> Cells {
    const MONTHS: &[&str] = &["", "January", "", "February", "", "Total Q1"];
    Cells::new(
        1,
        &[
            &[
                "Turnover Report 2026 for Supplier:",
                "",
                "Acme",
                "",
                "Currency:",
                "EUR",
            ],
            &["TOTAL", "All Locations"],
            MONTHS,
            &["Total (Month)", "30", "", total, "", "37"],
            &[],
            &["Product Groups*", "Fulfilment centre(s) Poland"],
            MONTHS,
            &["Tax Rate", "0", "0.08", "0", "0.08", "0"],
            &["DRY", "10", "", "0", "5.5", "15.5"],
            &["WET", "20", "0", "", "", "20"],
            &["Total", "30", "0", "0", "5.5", "35.5"],
            &[],
            &["Product Groups* Austria", "Fulfilment centre(s) Austria"],
            MONTHS,
            &["Tax Rate", "rate 1", "rate 2", "rate 1", "rate 2"],
            &["DRY", "", "", "1.5"],
            &["Total", "0", "0", "1.5"],
        ],
    )
}

#[test]
fn test_report_reads_a_turnover_report() -> Result<()> {
    let report = read(&turnover("7"))?;
    let rate = ReportedVat::Rate;
    assert_eq!(
        report.key(),
        ReportKey {
            format: ReportFormat::Turnover,
            supplier: "Acme".to_owned(),
        }
    );
    assert_eq!(report.supplier.as_deref(), Some("Acme"));
    assert_eq!((report.year, report.currency.as_str()), (2026, "EUR"));
    assert_eq!(
        report.lines,
        [
            line("DRY", "Poland", 1, rate(Decimal::ZERO), "10")?,
            line("DRY", "Poland", 2, rate(8.into()), "5.5")?,
            line("WET", "Poland", 1, rate(Decimal::ZERO), "20")?,
            line("DRY", "Austria", 2, ReportedVat::Unknown, "1.5")?,
        ]
    );
    assert_eq!(report.lines.last().and_then(|line| line.country), None);
    assert_eq!(report.stated_total, Some(37.into()));
    assert!(report.adds_up());
    assert!(!read(&turnover("8"))?.adds_up());
    Ok(())
}

#[test]
fn test_report_reads_invoices_by_brand() -> Result<()> {
    let report = read(&Cells::new(
        1,
        &[
            &[
                "Type",
                "Brand/Equity",
                "EUR",
                "Billing Date",
                "CTRY",
                "Month",
            ],
            &["Sale", "Dry", "-10.5", "46024", "PL", "1"],
            &["Sale", "Wet", "2", "46082", "AT", "3"],
            &["Sale", "Wet", "0", "46082", "PL", "3"],
        ],
    ))?;
    assert_eq!(report.supplier, None);
    assert_eq!(report.key().format, ReportFormat::InvoicesByBrand);
    assert_eq!((report.year, report.currency.as_str()), (2026, "EUR"));
    assert_eq!(
        report.lines,
        [
            line("Dry", "PL", 1, ReportedVat::Unknown, "10.5")?,
            line("Wet", "AT", 3, ReportedVat::Unknown, "-2")?,
        ]
    );
    assert_eq!(report.total(), "8.5".parse()?);
    assert!(report.adds_up(), "without a total of its own");
    Ok(())
}

const BY_COUNTRY: &[&str] = &[
    "Ship to Country",
    "Calendar day",
    "Invoiced NIV",
    "Currency",
    "Domestic/Cross border",
    "Month",
];

#[test]
fn test_report_reads_invoices_by_country() -> Result<()> {
    let report = read(&Cells::new(
        1,
        &[
            &["Sales Summary"],
            &[],
            BY_COUNTRY,
            &["HU", "46204", "10", "EUR", "Domestic", "7"],
            &["PL", "46204", "5", "EUR", "Crossborder", "7"],
            &["", "", "15"],
        ],
    ))?;
    assert_eq!(
        report.lines,
        [
            line("", "HU", 7, ReportedVat::Domestic, "10")?,
            line("", "PL", 7, ReportedVat::CrossBorder, "5")?,
        ]
    );
    assert_eq!(report.key().format, ReportFormat::InvoicesByCountry);
    assert_eq!(report.stated_total, Some(15.into()));
    assert!(report.adds_up());
    Ok(())
}

#[test]
fn test_report_names_the_line_it_cannot_read() {
    for (bad, reason) in [
        (["PL", "46204", "five", "EUR", "Domestic", "7"], "no amount"),
        (["PL", "46204", "5", "EUR", "Domestic", "13"], "no month"),
        (
            ["PL", "46204", "5", "USD", "Domestic", "7"],
            "another currency",
        ),
    ] {
        let good: &[&str] = &["HU", "46204", "10", "EUR", "Domestic", "7"];
        let result = Report::read(&Cells::new(1, &[BY_COUNTRY, good, &bad]));
        assert_eq!(result, Err(CoreError::BadReport { row: 3, reason }));
    }
}

#[test]
fn test_report_leaves_other_sheets_alone() -> Result<()> {
    let other = Cells::new(1, &[&["Ship-to", "Country"], &["1", "PL"]]);
    assert_eq!(Report::read(&other)?, None);
    assert_eq!(Report::read(&Cells::default())?, None);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_report_loses_no_invoice(
        invoices in prop::collection::vec((-1_000_000_i64..1_000_000, 1_u8..=12, 0_usize..12), 1..20),
    ) {
        let places = ["BE", "CZ", "DE", "ES", "FR", "GB", "HU", "IT", "NL", "PL", "SK", "AT"];
        let texts: Vec<[String; 6]> = invoices
            .iter()
            .map(|(cents, month, place)| {
                [
                    places.get(*place).copied().unwrap_or_default().to_owned(),
                    "46204".to_owned(),
                    Decimal::new(*cents, 2).to_string(),
                    "EUR".to_owned(),
                    "Domestic".to_owned(),
                    month.to_string(),
                ]
            })
            .collect();
        let texts: Vec<Vec<&str>> = texts
            .iter()
            .map(|line| line.iter().map(String::as_str).collect())
            .collect();
        let rows: Vec<&[&str]> = std::iter::once(BY_COUNTRY)
            .chain(texts.iter().map(Vec::as_slice))
            .collect();
        let report = Report::read(&Cells::new(1, &rows));
        let sum: i64 = invoices.iter().map(|(cents, ..)| cents).sum();
        let total = report.ok().flatten().map(|report| report.total());
        prop_assert_eq!(total, Some(Decimal::new(sum, 2)));
    }
}
