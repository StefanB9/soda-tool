use anyhow::{Context, Result};
use proptest::prelude::*;

use super::*;
use crate::{check::Group, layout::test_support::Cells};

type Rows<'a> = &'a [&'a [&'a str]];

/// What differs: whether its month is still running, and per place the cell,
/// what it is about and what it shows.
type Found = Vec<(bool, Vec<[String; 3]>)>;

fn compared(data: Data, workbook: Rows<'_>, source: Rows<'_>) -> Result<Found> {
    let quarter = Quarter::new(2026, 3).context("Q3")?;
    let (workbook, source) = (Cells::new(1, workbook), Cells::new(1, source));
    let found = compare_source(data, ("Sheet", &workbook), &source, quarter)?;
    found
        .into_iter()
        .map(|finding| {
            let Cause::Outdated { running, .. } = finding.cause else {
                anyhow::bail!("{:?}", finding.cause);
            };
            let places = finding.places.into_iter();
            let places = places.map(|place| [place.cell, place.about, place.shows]);
            Ok((running, places.collect()))
        })
        .collect()
}

fn place(cell: &str, about: &str, shows: &str) -> [String; 3] {
    [cell, about, shows].map(str::to_owned)
}

#[test]
fn test_volumes_separate_closed_and_running_months() -> Result<()> {
    let workbook: Rows<'_> = &[
        &[],
        &[
            "Supplier (manual)",
            "Contractor",
            "Sum of PV Sep 26",
            "Sum of PV Oct 26",
            "Sum of PV 2026 YE (est.)",
        ],
        &["Acme", "One", "100", "7", "50"],
        &["Bolt", "One", "20", "7", "50"],
        &["Grand Total", "", "120", "14", "100"],
    ];
    let source: Rows<'_> = &[
        &[
            "PV Sep 26",
            "PV Oct 26",
            "PV Nov 26",
            "Supplier (manual)",
            "Contractor",
            "PV 2026 YE (est.)",
        ],
        &["60", "7", "9", "ACME", "One", "50"],
        &["40", "", "", "Acme", "One", ""],
        &["1500", "8", "", "Bolt", "One", "50.004"],
        &["5", "", "", "Dune", "One", ""],
        &["0", "", "", "Echo", "One", ""],
    ];
    assert_eq!(
        compared(Data::Volumes, workbook, source)?,
        [
            (
                false,
                vec![
                    place(
                        "C4",
                        "Bolt-One, PV Sep 26",
                        "20.00 here, 1,500.00 in the file"
                    ),
                    place("", "Dune-One, PV Sep 26", "nothing here, 5.00 in the file"),
                ]
            ),
            (
                true,
                vec![place(
                    "D4",
                    "Bolt-One, PV Oct 26",
                    "7.00 here, 8.00 in the file"
                )]
            ),
        ]
    );
    assert_eq!(compared(Data::Estimates, workbook, source)?, []);
    Ok(())
}

#[test]
fn test_currency_figures_are_added_up_per_month() -> Result<()> {
    let workbook: Rows<'_> = &[
        &["Calendar year", "2026"],
        &[
            "Company code",
            "Vendor",
            "Supplier (manual)",
            "Document foreign currency",
            "8",
            "9",
            "10",
            "Q1",
            "Vendor",
        ],
        &["1000", "200", "Acme", "USD", "30", "5", "", "3", "200"],
    ];
    let source: Rows<'_> = &[
        &[
            "Calendar year",
            "Posting period",
            "Company code",
            "Vendor",
            "Document foreign currency",
            "PV doc curr.",
        ],
        &["2026", "8", "1000", "200", "USD", "10"],
        &["2026", "8", "1000", "200", "USD", "20"],
        &["2026", "9", "1000", "200", "USD", "6"],
        &["2026", "10", "1000", "200", "USD", "9"],
        &["2025", "9", "1000", "200", "USD", "99"],
    ];
    assert_eq!(
        compared(Data::Currency, workbook, source)?,
        [
            (
                false,
                vec![place(
                    "F3",
                    "Acme: 1000, 200, USD, month 9",
                    "5.00 here, 6.00 in the file"
                )]
            ),
            (
                true,
                vec![place(
                    "G3",
                    "Acme: 1000, 200, USD, month 10",
                    "nothing here, 9.00 in the file"
                )]
            ),
        ]
    );
    Ok(())
}

#[test]
fn test_rates_compare_only_the_workbooks_currencies() -> Result<()> {
    let workbook: Rows<'_> = &[
        &["", "46204", "46235", "46266", "46296"],
        &["Average of USD", "1.1", "1.2", "1.3", ""],
    ];
    let source: Rows<'_> = &[
        &["Month", "USD", "CZK"],
        &["46204", "1.1", "24"],
        &["46235", "1.25", "24"],
        &["46266", "1.3", "24"],
        &["46296", "1.4", "24"],
        &["45839", "1.0", "25"],
    ];
    assert_eq!(
        compared(Data::Rates, workbook, source)?,
        [
            (
                false,
                vec![place("C2", "USD, month 8", "1.2 here, 1.25 in the file")]
            ),
            (
                true,
                vec![place(
                    "E2",
                    "USD, month 10",
                    "nothing here, 1.4 in the file"
                )]
            ),
        ]
    );
    Ok(())
}

const BOOKINGS: Rows<'_> = &[
    &[
        "company Code Name",
        "Vendor",
        "Quarter",
        "G/L Account",
        "Calendar year",
        "Document foreign currency",
        "Amount in document currency",
    ],
    &["One SE", "200", "2", "700001", "2026", "EUR", "100"],
    &["One SE", "200", "3", "700001", "2026", "EUR", "30"],
    &["One SE", "200", "3", "700002", "2026", "EUR", "70"],
    &["One SE", "200", "3", "999999", "2026", "EUR", "5"],
    &["One SE", "200", "4", "700002", "2026", "EUR", "70"],
    &["One SE", "200", "3", "700002", "2025", "EUR", "70"],
];

#[test]
fn test_split_compares_shares_of_the_listed_accounts() -> Result<()> {
    let quarter = |first, second| -> Result<_> {
        compared(
            Data::Split,
            &[
                &["", "", "", "700001", "700002"],
                &[
                    "company Code Name",
                    "Vendor",
                    "Document foreign currency",
                    "3.2026",
                    "3.2026",
                ],
                &["One SE", "200", "EUR", first, second],
            ],
            BOOKINGS,
        )
    };
    assert_eq!(quarter("0.3", "0.7")?, []);
    assert_eq!(
        quarter("0.3", "0.6")?,
        [(
            false,
            vec![place(
                "E3",
                "One SE, 200, EUR, account 700002",
                "0.6 here, 0.7 in the file"
            )]
        )]
    );
    let year = compared(
        Data::SplitYear,
        &[
            &[
                "company Code Name",
                "Vendor",
                "Document foreign currency",
                "700001",
                "700002",
            ],
            &["One SE", "200", "EUR", "0.65", "0.35"],
        ],
        BOOKINGS,
    )?;
    assert_eq!(year, []);
    Ok(())
}

#[test]
fn test_talks_compare_shared_columns_of_the_year() -> Result<()> {
    let found = compared(
        Data::Talks,
        &[
            &[
                "Pur. Org.",
                "Supplier (manual)",
                "Year",
                "Status of Agreement",
                "Bonus (%)",
                "Check",
            ],
            &["one", "Acme", "2026", "closed", "0.01", "1"],
            &["one", "Bolt", "2026", "signed", "", "1"],
        ],
        &[
            &[
                "Pur. Org.",
                "Supplier (manual)",
                "Year",
                "Bonus (%)",
                "Status of Agreement",
                "Department",
            ],
            &["one", "Acme", "2026", "0.02", "signed", "Food"],
            &["one", "Acme", "2025", "0.05", "signed", "Food"],
            &["one", "Bolt", "2026", "0", "signed", "Food"],
        ],
    )?;
    assert_eq!(
        found,
        [(
            false,
            vec![
                place("E2", "Acme, one, Bonus (%)", "0.01 here, 0.02 in the file"),
                place(
                    "D2",
                    "Acme, one, Status of Agreement",
                    "closed here, signed in the file"
                ),
            ]
        )]
    );
    Ok(())
}

#[test]
fn test_growth_names_columns_that_got_lost() -> Result<()> {
    let source: Rows<'_> = &[
        &["", "", "300", "400"],
        &[
            "Supplier (manual)",
            "Pur. Org.",
            "Sum of Net Sales 2025",
            "Sum of Net Sales 2026",
        ],
        &["Acme", "one", "300", "400"],
    ];
    let whole = compared(Data::Growth, source, source)?;
    assert_eq!(whole, []);
    let lost = compared(
        Data::Growth,
        &[&["Supplier (manual)", "Pur. Org."], &["Acme", "one"]],
        source,
    )?;
    assert_eq!(
        lost,
        [(
            false,
            vec![place("", "", "the columns with the net sales are missing")]
        )]
    );
    Ok(())
}

#[test]
fn test_weights_match_articles() -> Result<()> {
    let workbook: Rows<'_> = &[
        &[
            "ap_id",
            "article",
            "article_weight",
            "total_weight_2025_ytd",
            "total_weight_2026_ytd",
        ],
        &["11", "Dry food", "x", "50", "20"],
    ];
    assert!(has_weights(&Cells::new(1, workbook)));
    assert!(!has_weights(&Cells::new(1, &[&["article"]])));
    let found = compared(
        Data::Weights,
        workbook,
        &[
            &["", "", "2025 qty", "2025 kg", "2026 kg"],
            &["PhyA - Physical Article", "", "PC", "50", "95"],
            &["Overall Result", "", "", "50", "95"],
            &["11", "Dry food", "5", "50", "90"],
            &["12", "Wet food", "", "", "5"],
        ],
    )?;
    assert_eq!(
        found,
        [(
            false,
            vec![
                place("E2", "11 Dry food, 2026", "20.00 here, 90.00 in the file"),
                place("", "12 Wet food, 2026", "nothing here, 5.00 in the file"),
            ]
        )]
    );
    Ok(())
}

#[test]
fn test_compare_source_names_a_missing_column() {
    let found = compared(Data::Volumes, &[&["Contractor"]], &[]);
    let error = found.err().map(|error| error.to_string());
    assert!(
        error.is_some_and(|error| error.contains("Supplier (manual)")),
        "the column is not named"
    );
}

#[test]
fn test_wrong_years_reads_the_queries_filters() {
    let queries = "section Section1;\n\nshared #\"Talks Import\" = let\n    Rows = \
                   Table.SelectRows(Source, each ([Year] = 2025))\nin\n    Rows;\n\nshared Talks \
                   = let\n    Rows = Table.SelectRows(Source, each ([Calendar year] = \
                   2026))\nin\n    Rows;\n\nshared Plain = let\n    Kept = {\"Year\", \"PV \
                   2025\"}\nin\n    Kept;";
    let found = wrong_years(queries, 2026);
    let causes: Vec<_> = found.iter().map(|finding| finding.cause.clone()).collect();
    assert_eq!(
        causes,
        [Cause::QueryYear {
            query: "Talks Import".to_owned(),
            year: 2025
        }]
    );
    assert!(
        found
            .iter()
            .all(|finding| finding.group() == Group::Outdated)
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_volumes_find_exactly_the_changed_suppliers(
        rows in proptest::collection::btree_map("[a-f]{1,3}", (0_i64..9999, 0_i64..9999), 0..8),
    ) {
        let sheet = |header: &str, side: fn(&(i64, i64)) -> i64| {
            let lines: Vec<[String; 3]> = rows
                .iter()
                .map(|(name, cents)| {
                    [name.clone(), "One".to_owned(), Decimal::new(side(cents), 2).to_string()]
                })
                .collect();
            let lines: Vec<Vec<&str>> = lines
                .iter()
                .map(|line| line.iter().map(String::as_str).collect())
                .collect();
            let head = ["Supplier (manual)", "Contractor", header];
            let mut all: Vec<&[&str]> = vec![&head];
            all.extend(lines.iter().map(Vec::as_slice));
            Cells::new(1, &all)
        };
        let workbook = sheet("Sum of PV Jan 26", |cents| cents.0 * 1000);
        let source = sheet("PV Jan 26", |cents| cents.1 * 1000);
        let Some(quarter) = Quarter::new(2026, 3) else {
            return Err(TestCaseError::fail("Q3"));
        };
        let found = compare_source(Data::Volumes, ("Sheet", &workbook), &source, quarter)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let places: usize = found.iter().map(|finding| finding.places.len()).sum();
        let changed = rows.values().filter(|(here, there)| here != there).count();
        prop_assert_eq!(places, changed);
    }
}
