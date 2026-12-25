use anyhow::{Context, Result};
use proptest::prelude::*;
use rust_decimal::Decimal;

use super::*;
use crate::{
    DetailColumns, Figure, Quarter, Report, ReportFormat, ReportLine, Split,
    layout::test_support::Cells,
};

/// Poland and Hungary, 0% and charged, for the second and third quarter.
const HEAD: [&[&str]; 3] = [
    &[
        "", "", "", "", "", "", "", "", "", "", "PL", "PL", "HU", "HU", "PL", "PL", "HU", "HU",
    ],
    &[
        "", "", "", "", "", "", "", "", "", "", "Q2", "Q2", "Q2", "Q2", "Q3", "Q3", "Q3", "Q3",
    ],
    &[
        "S_ID",
        "Supplier",
        "Description",
        "SAP Number",
        "Q1",
        "Q2",
        "Q3",
        "Q4",
        "currency",
        "SAP or Supplier",
        "0%/8%",
        "0.08",
        "0%/27%",
        "0.27",
        "0%/8%",
        "0.08",
        "0%/27%",
        "0.27",
    ],
];

struct Book {
    rows: Vec<SupplierRow>,
    columns: DetailColumns,
    split: Split,
}

impl Book {
    /// A sheet whose rows have a description and eight figures.
    fn new(rows: &[(&str, [&str; 8])]) -> Result<Self> {
        let lines: Vec<Vec<&str>> = rows
            .iter()
            .map(|(description, figures)| {
                [
                    "4",
                    "Acme Pet",
                    description,
                    "77",
                    "",
                    "",
                    "",
                    "",
                    "EUR",
                    "Supplier",
                ]
                .into_iter()
                .chain(*figures)
                .collect()
            })
            .collect();
        let sheet: Vec<&[&str]> = HEAD
            .into_iter()
            .chain(lines.iter().map(Vec::as_slice))
            .collect();
        let grid = Cells::new(4, &sheet);
        let columns = DetailColumns::read(&grid)?;
        Ok(Self {
            rows: read_supplier_rows(&grid, &columns)?,
            columns,
            split: Split::read(&Cells::new(
                1,
                &[
                    &["1", "PL - deductable 8%", "Tax %", "", "1", "2"],
                    &[
                        "1",
                        "PL - deductable 8%",
                        "0.08",
                        "Vendor",
                        "3.2026",
                        "3.2026",
                    ],
                    &["2", "HU - intracommunity 27%", "0", "77", "0.5", "0.5"],
                ],
            ))?,
        })
    }

    fn workbook(&self) -> Workbook<'_> {
        Workbook {
            rows: &self.rows,
            columns: &self.columns,
            split: &self.split,
        }
    }
}

fn line(group: &str, place: &str, month: u8, vat: ReportedVat, amount: &str) -> Result<ReportLine> {
    Ok(ReportLine {
        group: group.to_owned(),
        place: place.to_owned(),
        country: Country::from_code(place),
        month,
        vat,
        amount: amount.parse()?,
    })
}

fn report(lines: Vec<ReportLine>) -> Report {
    Report {
        format: ReportFormat::Turnover,
        supplier: Some("Acme Pet Food".to_owned()),
        year: 2026,
        currency: "EUR".to_owned(),
        lines,
        stated_total: None,
    }
}

/// July to September in Poland, so that no month is missing.
fn quarter_lines(group: &str) -> Result<Vec<ReportLine>> {
    [(7, "10"), (8, "20.5"), (9, "30")]
        .into_iter()
        .map(|(month, amount)| line(group, "PL", month, ReportedVat::Unknown, amount))
        .collect()
}

fn choices(report: &Report, rows: &[(&str, &str)]) -> SupplierChoices {
    SupplierChoices {
        rows: rows
            .iter()
            .map(|(group, name)| {
                let key = GroupKey {
                    report: report.key(),
                    group: (*group).to_owned(),
                };
                (key, (*name).to_owned())
            })
            .collect(),
        ..SupplierChoices::default()
    }
}

fn q3() -> Result<Quarter> {
    Quarter::new(2026, 3).context("a valid quarter")
}

/// Row, column, amount and state of every cell.
fn cells(plan: &SupplierPlan) -> Vec<(u32, u32, String, CellState)> {
    plan.cells
        .iter()
        .map(|cell| {
            let amount = cell.amount.normalize().to_string();
            (cell.row, cell.column, amount, cell.state)
        })
        .collect()
}

const NONE: [&str; 8] = [""; 8];

#[test]
fn test_supplier_rows_leave_out_calculated_and_other_rows() -> Result<()> {
    let sums = ["", "", "", "", "=O8", "=P8", "=Q8", "=R8"];
    let book = Book::new(&[
        ("Total", sums),
        ("Dry - Jul", ["5", " ", "", "=1+1", "", "", "", ""]),
    ])?;
    let [row] = book.rows.as_slice() else {
        anyhow::bail!("not one row: {:?}", book.rows);
    };
    assert_eq!((row.row, row.name.as_str()), (8, "Dry"));
    assert_eq!(row.months, 7..=7);
    assert_eq!((row.vendor.as_str(), row.currency.as_str()), ("77", "EUR"));
    assert_eq!(
        row.figures,
        BTreeMap::from([(11, Figure::Number(5.into())), (14, Figure::Protected)])
    );
    Ok(())
}

#[test]
fn test_supplier_rows_need_their_columns() {
    let grid = Cells::new(1, &[&["S_ID", "Q1", "Q2", "Q3", "Q4"]]);
    let columns = DetailColumns::default();
    assert_eq!(
        read_supplier_rows(&grid, &columns).err(),
        Some(crate::CoreError::MissingHeader("column \"Supplier\""))
    );
}

#[test]
fn test_plan_uses_the_split_and_adds_months() -> Result<()> {
    let book = Book::new(&[("Dry", ["", "44", "", "", "", "", "", ""])])?;
    let mut lines = quarter_lines("DRY")?;
    lines.push(line("DRY", "HU", 7, ReportedVat::Unknown, "7")?);
    lines.push(line("DRY", "HU", 4, ReportedVat::Unknown, "99")?);
    let report = report(lines);
    let choices = choices(&report, &[("DRY", "Dry")]);
    let plan = plan("4", &[&report], book.workbook(), &choices, q3()?);
    assert_eq!(plan.open, []);
    assert_eq!(
        cells(&plan),
        [
            (7, 16, "60.5".to_owned(), CellState::Empty),
            (7, 17, "7".to_owned(), CellState::Empty),
        ]
    );
    assert_eq!(plan.total, "67.5".parse()?);
    assert_eq!(
        plan.cells.first().and_then(|cell| cell.previous),
        Some(44.into())
    );
    Ok(())
}

#[test]
fn test_plan_puts_months_into_their_rows() -> Result<()> {
    let book = Book::new(&[
        ("Dry - Apr", ["", "3", "", "", "", "", "", ""]),
        ("Dry - Jul", NONE),
        ("Dry - Aug", NONE),
    ])?;
    let report = report(quarter_lines("DRY")?);
    let choices = choices(&report, &[("DRY", "Dry")]);
    let plan = plan("4", &[&report], book.workbook(), &choices, q3()?);
    assert_eq!(
        cells(&plan),
        [
            (8, 16, "10".to_owned(), CellState::Empty),
            (9, 16, "20.5".to_owned(), CellState::Empty),
        ]
    );
    assert_eq!(plan.open, [Open::Row("Dry".to_owned(), 9)]);
    let previous: Vec<_> = plan.cells.iter().map(|cell| cell.previous).collect();
    assert_eq!(previous, [Some(3.into()), None], "April stands for July");
    Ok(())
}

#[test]
fn test_plan_compares_with_the_cells() -> Result<()> {
    for (figures, state) in [
        (["", "60.5", "", ""], CellState::Same),
        (["", "60.51", "", ""], CellState::Same),
        (["", "60", "", ""], CellState::Differs),
        (["", "=30+30.5", "", ""], CellState::Protected),
        (["60.5", "", "", ""], CellState::Elsewhere),
        (["0", "", "", ""], CellState::Empty),
        (["", "", "5", ""], CellState::Empty),
    ] {
        let [a, b, c, d] = figures;
        let book = Book::new(&[("Dry", ["", "", "", "", a, b, c, d])])?;
        let report = report(quarter_lines("DRY")?);
        let choices = choices(&report, &[("DRY", "Dry")]);
        let plan = plan("4", &[&report], book.workbook(), &choices, q3()?);
        let states: Vec<_> = plan.cells.iter().map(|cell| cell.state).collect();
        assert_eq!(states, [state], "{figures:?}");
    }
    Ok(())
}

#[test]
fn test_plan_names_figures_that_no_report_explains() -> Result<()> {
    let book = Book::new(&[
        ("Dry", ["9", "", "", "", "0", "", "5", ""]),
        ("Other", ["", "", "", "", "5", "", "", ""]),
    ])?;
    let report = report(quarter_lines("DRY")?);
    let choices = choices(&report, &[("DRY", "Dry")]);
    let plan = plan("4", &[&report], book.workbook(), &choices, q3()?);
    assert_eq!(plan.unexplained, [(7, 17)]);
    Ok(())
}

#[test]
fn test_plan_follows_what_the_report_says_about_vat() -> Result<()> {
    let book = Book::new(&[("Dry", NONE)])?;
    let rate = |percent: i64| ReportedVat::Rate(percent.into());
    // Poland has only charged bookings and Hungary only uncharged ones.
    for (place, vat, counts, column) in [
        ("PL", rate(8), true, Some(16)),
        ("HU", rate(27), true, Some(18)),
        ("HU", rate(27), false, Some(17)),
        ("HU", rate(0), true, Some(17)),
        ("HU", ReportedVat::Domestic, false, Some(18)),
        ("HU", ReportedVat::CrossBorder, false, Some(17)),
        ("PL", ReportedVat::CrossBorder, false, None),
        ("PL", rate(5), true, None),
        ("GB", ReportedVat::Unknown, false, None),
    ] {
        let mut lines = Vec::new();
        for month in 7..=9 {
            lines.push(line("DRY", place, month, vat, "1")?);
        }
        let report = report(lines);
        let mut choices = choices(&report, &[("DRY", "Dry")]);
        choices.rates_count.insert(report.key(), counts);
        let plan = plan("4", &[&report], book.workbook(), &choices, q3()?);
        let columns: Vec<_> = plan.cells.iter().map(|cell| cell.column).collect();
        assert_eq!(columns, Vec::from_iter(column), "{place} {vat:?}");
        assert_eq!(plan.open.is_empty(), column.is_some(), "{place} {vat:?}");
    }
    Ok(())
}

#[test]
fn test_plan_prefers_the_column_chosen_by_hand() -> Result<()> {
    let book = Book::new(&[("Dry", NONE)])?;
    let report = report(quarter_lines("DRY")?);
    let mut choices = choices(&report, &[("DRY", "Dry")]);
    let key = VatKey {
        supplier_id: "4".to_owned(),
        name: "Dry".to_owned(),
        country: Country::Pl,
        reported: ReportedVat::Unknown,
    };
    let vat = Vat::new(8.into(), false).context("a rate")?;
    choices.vats.insert(key.clone(), vat);
    let plan = plan("4", &[&report], book.workbook(), &choices, q3()?);
    let chosen: Vec<_> = plan
        .cells
        .iter()
        .map(|cell| (cell.column, cell.vat, &cell.key))
        .collect();
    assert_eq!(chosen, [(15, vat, &key)]);
    Ok(())
}

#[test]
fn test_plan_lists_what_is_open() -> Result<()> {
    let book = Book::new(&[("Dry", NONE)])?;
    let mut lines = quarter_lines("DRY")?;
    lines.push(line("WET", "PL", 7, ReportedVat::Unknown, "1")?);
    lines.push(line("DRY", "AT", 7, ReportedVat::Unknown, "1")?);
    lines.retain(|line| line.month == 7);
    let mut report = report(lines);
    report.stated_total = Some(1.into());
    report.currency = "PLN".to_owned();
    report.year = 2025;
    let key = report.key();
    let choices = choices(&report, &[("DRY", "Dry")]);
    let plan = plan("4", &[&report], book.workbook(), &choices, q3()?);
    assert_eq!(
        plan.open,
        [
            Open::Total(key.clone()),
            Open::Year(key.clone(), 2025),
            Open::Months(key.clone(), vec![8, 9]),
            Open::Group(key.clone(), "WET".to_owned()),
            Open::Country(key.clone(), "AT".to_owned()),
            Open::Currency(key, 7),
        ]
    );
    Ok(())
}

#[test]
fn test_suggestion_finds_groups_that_explain_the_figures() -> Result<()> {
    let book = Book::new(&[
        ("Dry, Snacks", ["", "17", "2", "", "", "", "", ""]),
        ("Rest", ["", "5", "", "", "", "", "", ""]),
    ])?;
    let mut lines = Vec::new();
    for (group, place, amount) in [
        ("D1", "PL", "10"),
        ("D2", "PL", "7"),
        ("D2", "HU", "2"),
        ("OTHER", "PL", "5"),
    ] {
        for (month, amount) in [(4, amount), (5, "1"), (6, "-1")] {
            lines.push(line(group, place, month, ReportedVat::Unknown, amount)?);
        }
    }
    lines.push(line("NEW", "PL", 7, ReportedVat::Unknown, "3")?);
    let report = report(lines);
    let suggestion = suggest_rows(&report, "4", &book.rows, &book.columns);
    assert_eq!(suggestion.matches, 3);
    let rows: Vec<_> = suggestion
        .rows
        .iter()
        .map(|(group, name)| (group.as_str(), name.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("D1", "Dry, Snacks"),
            ("D2", "Dry, Snacks"),
            ("OTHER", "Rest")
        ],
        "nothing speaks for the new group"
    );
    assert_eq!(
        suggest_supplier(&report, &book.rows, &book.columns).as_deref(),
        Some("4")
    );
    Ok(())
}

#[test]
fn test_suggestion_falls_back_to_names() -> Result<()> {
    let two = Book::new(&[("Dry - Total", NONE), ("Rest", NONE)])?;
    let report = report(quarter_lines("DRY")?);
    let suggestion = suggest_rows(&report, "4", &two.rows, &two.columns);
    assert_eq!(suggestion.matches, 0);
    assert_eq!(
        suggestion.rows.get("DRY").map(String::as_str),
        Some("Dry - Total")
    );
    assert_eq!(
        suggest_supplier(&report, &two.rows, &two.columns).as_deref(),
        Some("4"),
        "the names start alike"
    );
    let one = Book::new(&[("Q2", NONE), ("Q3", NONE)])?;
    let suggestion = suggest_rows(&report, "4", &one.rows, &one.columns);
    assert_eq!(
        suggestion.rows.get("DRY").map(String::as_str),
        Some(""),
        "there is only one place"
    );
    Ok(())
}

#[test]
fn test_suggestion_trusts_rates_that_explain_the_figures() -> Result<()> {
    let rate = |percent: i64| ReportedVat::Rate(percent.into());
    // The split has only uncharged bookings in Hungary.
    for (figures, vat, counts) in [
        (["", "", "", "3"], rate(27), true),
        (["", "", "3", ""], rate(27), false),
        (["", "", "3", ""], rate(0), false),
        (["", "", "", ""], rate(27), false),
    ] {
        let [a, b, c, d] = figures;
        let book = Book::new(&[("Dry", ["", "", "", "", a, b, c, d])])?;
        let mut lines = Vec::new();
        for month in 7..=9 {
            lines.push(line("DRY", "HU", month, vat, "1")?);
        }
        let report = report(lines);
        let choices = choices(&report, &[("DRY", "Dry")]);
        assert_eq!(
            suggest_rates_count(&report, "4", book.workbook(), &choices),
            counts,
            "{figures:?} {vat:?}"
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_plan_without_open_points_loses_nothing(
        lines in prop::collection::vec((0_usize..3, 0_usize..2, 1_u8..=12, -99_999_i64..99_999), 0..30),
    ) {
        let book = Book::new(&[("Dry", NONE), ("Wet - Jul", NONE), ("Wet - Aug", NONE)]);
        let book = book.map_err(|error| TestCaseError::fail(error.to_string()))?;
        let groups = ["DRY", "WET", "NEW"];
        let mut lines: Vec<ReportLine> = lines
            .into_iter()
            .filter_map(|(group, place, month, cents)| {
                Some(ReportLine {
                    group: (*groups.get(group)?).to_owned(),
                    place: String::new(),
                    country: [Country::Pl, Country::Hu].get(place).copied(),
                    month,
                    vat: ReportedVat::Unknown,
                    amount: Decimal::new(cents, 2),
                })
            })
            .collect();
        // Every month of the quarter has a line.
        lines.extend((7..=9).map(|month| ReportLine {
            group: "DRY".to_owned(),
            place: String::new(),
            country: Some(Country::Pl),
            month,
            vat: ReportedVat::Unknown,
            amount: Decimal::ONE,
        }));
        let expected: Decimal = lines
            .iter()
            .filter(|line| (7..=9).contains(&line.month))
            .map(|line| line.amount)
            .sum();
        let settled = lines.iter().filter(|line| (7..=9).contains(&line.month)).all(|line| {
            line.group == "DRY" || (line.group == "WET" && line.month < 9)
        });
        let report = report(lines);
        let choices = choices(&report, &[("DRY", "Dry"), ("WET", "Wet")]);
        let quarter = q3().map_err(|error| TestCaseError::fail(error.to_string()))?;
        let plan = plan("4", &[&report], book.workbook(), &choices, quarter);
        prop_assert_eq!(plan.total, expected);
        prop_assert_eq!(plan.open.is_empty(), settled);
        if settled {
            let filled: Decimal = plan.cells.iter().map(|cell| cell.amount).sum();
            prop_assert_eq!(filled, expected);
        }
    }
}
