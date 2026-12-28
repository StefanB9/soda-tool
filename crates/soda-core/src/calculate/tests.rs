use anyhow::{Context, Result};

use super::*;
use crate::layout::{Content, Formula, Value, test_support::Cells};

const HEAD: [&str; 34] = [
    "Condition ID",
    "Supplier (manual)",
    "Marker Supplier (manual)",
    "Currency (manual)",
    "Description (on JV)",
    "Invoicing",
    "JV SIGNED",
    "status of agreement (categorisation)",
    "Condition to be not considered",
    "Match Manual Entries",
    "Identifier (for match only)",
    "Levels in € / %",
    "Interpolation",
    "Incremental bonus",
    "Base 2025",
    "Agreed Base 2025",
    "Base 2026",
    "Growth level 1",
    "Growth level 2",
    "Growth level 3",
    "Discount in € / %",
    "Discount level 1",
    "Discount level 2",
    "Discount level 3",
    "Condition date (one-off)",
    "% Growth of PV",
    "Reached Level",
    "reached Level in %",
    "value considered (€)",
    "To be invoiced Q1 (curr.)",
    "To be invoiced Q2 (curr.)",
    "To be invoiced Q3 (curr.)",
    "To be invoiced Q4 (curr.)",
    "PV YE est. (curr.)",
];

/// 2% of Acme's 1000 USD, at 2 USD per euro, as Excel shows it.
const GOOD: [(&str, &str); 26] = [
    ("Condition ID", "W-1"),
    ("Supplier (manual)", "Acme"),
    ("Marker Supplier (manual)", "Acme-X"),
    ("Currency (manual)", "USD"),
    ("Description (on JV)", "Bonus"),
    ("Invoicing", "quarterly"),
    ("JV SIGNED", "yes"),
    ("status of agreement (categorisation)", "certain"),
    ("Match Manual Entries", "Manual"),
    ("Identifier (for match only)", "total"),
    ("Levels in € / %", "in €"),
    ("Interpolation", "no"),
    ("Incremental bonus", "no"),
    ("Base 2025", "800"),
    ("Base 2026", "1000"),
    ("Growth level 1", "0"),
    ("Discount in € / %", "in %"),
    ("Discount level 1", "0.02"),
    ("Reached Level", "1"),
    ("reached Level in %", "0.02"),
    ("value considered (€)", "10"),
    ("To be invoiced Q1 (curr.)", "2"),
    ("To be invoiced Q2 (curr.)", "4"),
    ("To be invoiced Q3 (curr.)", "6"),
    ("To be invoiced Q4 (curr.)", "0"),
    ("PV YE est. (curr.)", "1000"),
];

fn column(header: &str) -> Result<usize> {
    HEAD.iter()
        .position(|head| *head == header)
        .with_context(|| format!("no column {header}"))
}

/// `GOOD` with some columns changed.
fn line(changes: &[(&'static str, &'static str)]) -> Result<Vec<&'static str>> {
    let mut line = vec![""; HEAD.len()];
    for (header, value) in GOOD.iter().chain(changes) {
        *line.get_mut(column(header)?).context("no such column")? = value;
    }
    Ok(line)
}

/// A conditions sheet with one line per set of changes to `GOOD`, from row 4
/// on, and what finds a column by its header.
pub(super) fn sheet(
    lines: &[&[(&'static str, &'static str)]],
) -> Result<(Cells, impl Fn(&str) -> Option<u32>)> {
    let lines = lines
        .iter()
        .map(|changes| line(changes))
        .collect::<Result<Vec<_>>>()?;
    let [conditions, ..] = sheets(&lines);
    let find = |header: &str| u32::try_from(column(header).ok()?).ok()?.checked_add(1);
    Ok((conditions, find))
}

fn sheets(lines: &[Vec<&'static str>]) -> [Cells; 4] {
    let mut rows = vec![HEAD.as_slice()];
    rows.extend(lines.iter().map(Vec::as_slice));
    let conditions = Cells::new(3, &rows);
    let figures = Cells::new(
        2,
        &[
            &[
                "Supplier",
                "Description",
                "Q1",
                "Q2",
                "Q3",
                "Q4",
                "PV YE est.",
                "PV 2025",
            ],
            &["ACME", "Total", "100", "200", "300", "", "900", "800"],
            &["Acme", "Total", "", "", "", "", "100", ""],
            &["Acme", "Broken", "1", "2", "3", "", "#N/A", ""],
            &["Acme", "Late", "1", "2", "#N/A", "", "1000", ""],
        ],
    );
    let base = Cells::new(
        4,
        &[
            &[
                "Match Supplier & Contractor",
                "Sum of PV 2026 YTD",
                "Sum of PV Q1 2026",
                "Sum of PV Q2 2026",
                "Sum of PV Q3 2026",
                "Sum of PV Q4 2026",
                "Sum of PV 2025 FY",
                "Sum of PV 2026 YE (est.)",
            ],
            &["ACME-X", "6", "10", "20", "30", "", "40", "50"],
            &["acme-x", "9", "9", "9", "9", "9", "9", "9"],
        ],
    );
    let info = Cells::new(
        1,
        &[
            &["", "Exchange rates", "link"],
            &["", "USD", "2"],
            &["", "EUR", "1"],
            &["", "", ""],
            &["", "PLN", "4"],
            // 2026-07-31
            &["", "Reporting Month", "46234"],
        ],
    );
    [conditions, figures, base, info]
}

fn run([conditions, figures, base, info]: &[Cells; 4]) -> Result<Vec<Calculated>> {
    Ok(calculate(&CalculationSheets {
        conditions,
        figures,
        base,
        info,
    })?
    .conditions)
}

/// The one condition with some columns changed.
fn one(changes: &[(&'static str, &'static str)]) -> Result<Calculated> {
    let found = run(&sheets(&[line(changes)?]))?;
    assert_eq!(found.len(), 1);
    found.into_iter().next().context("no condition")
}

fn number(text: &str) -> Option<Decimal> {
    text.parse().ok()
}

#[test]
fn test_calculate_agrees_with_a_correct_workbook() -> Result<()> {
    let found = one(&[])?;
    assert_eq!((found.row, found.id.as_str()), (4, "W-1"));
    assert_eq!(found.supplier, "Acme");
    assert_eq!((found.currency.as_str(), found.rate), ("USD", number("2")));
    // Two rows have the same name; Excel adds them.
    let expected = Results {
        estimate: number("1000"),
        base: number("1000"),
        growth: None,
        level: number("1"),
        percent: number("0.02"),
        value: number("10"),
        quarters: ["2", "4", "6", "0"].map(number),
    };
    assert_eq!(found.app, Ok(expected.clone()));
    assert_eq!(found.excel, expected);
    assert!(!found.differs());
    assert_eq!((found.first_difference(), found.effect()), (None, None));
    assert!(found.taken.is_empty());
    Ok(())
}

#[test]
fn test_calculate_knows_the_quarters_with_a_figure() -> Result<()> {
    let entered = |changes| Ok::<_, anyhow::Error>(one(changes)?.terms.context("terms")?.entered);
    let late = [
        ("Identifier (for match only)", "Late"),
        ("Invoicing", "annually"),
    ];
    assert_eq!(entered(&late)?, [true, true, false, false]);
    assert_eq!(entered(&[])?, [false; 4], "one of two rows is empty");
    let volumes = [("Match Manual Entries", "")];
    assert_eq!(entered(&volumes)?, [false; 4], "nobody enters them");
    Ok(())
}

#[test]
fn test_calculate_uses_purchase_volumes_without_an_identifier() -> Result<()> {
    let found = one(&[
        ("Match Manual Entries", ""),
        ("Levels in € / %", "in %"),
        ("Currency (manual)", "EUR"),
    ])?;
    let app = found.app.clone().ok().context("not calculated")?;
    assert_eq!((app.estimate, app.growth), (number("50"), number("0.25")));
    assert_eq!(app.value, number("1"));
    let terms = found.terms.context("no terms")?;
    let volumes = ["10", "20", "30", "0"].map(|text| number(text).unwrap_or_default());
    assert_eq!(terms.volumes, volumes);
    Ok(())
}

#[test]
fn test_calculate_leaves_out_what_does_not_count() -> Result<()> {
    let sheets = sheets(&[
        line(&[("status of agreement (categorisation)", "old")])?,
        line(&[("Condition to be not considered", "46350")])?,
        line(&[("Condition ID", "_TEMP")])?,
        line(&[("Supplier (manual)", "")])?,
        line(&[("Condition ID", "W-2")])?,
    ]);
    let ids: Vec<String> = run(&sheets)?.into_iter().map(|found| found.id).collect();
    assert_eq!(ids, ["W-2"]);
    Ok(())
}

#[test]
fn test_calculate_reads_the_terms() -> Result<()> {
    let found = one(&[
        ("Invoicing", "one-off"),
        // 2026-08-31
        ("Condition date (one-off)", "46265"),
        ("JV SIGNED", "no"),
        ("Interpolation", "yes"),
        ("Incremental bonus", "yes"),
        ("Agreed Base 2025", "600"),
        ("Growth level 2", "500"),
        ("Discount level 2", "0.03"),
        // A discount without a level is never reached.
        ("Discount level 3", "0.04"),
    ])?;
    let terms = found.terms.context("no terms")?;
    assert_eq!(terms.invoicing, Invoicing::OneOff(Some(3)));
    assert!(!terms.signed && terms.interpolated && terms.incremental);
    assert_eq!(terms.agreed, number("600"));
    assert_eq!(terms.last_year, Decimal::from(800));
    assert_eq!(terms.levels.len(), 2);
    for (text, invoicing) in [
        ("annually", Invoicing::Annually),
        ("bi-annually", Invoicing::BiAnnually),
        ("one-off", Invoicing::OneOff(None)),
    ] {
        let terms = one(&[("Invoicing", text)])?.terms.context("no terms")?;
        assert_eq!(terms.invoicing, invoicing);
    }
    Ok(())
}

#[test]
fn test_calculate_says_why_it_cannot() -> Result<()> {
    let unclear = |column: &str, shows: &str| Problem::Unclear {
        column: column.to_owned(),
        shows: shows.to_owned(),
    };
    for (changes, problem) in [
        (
            vec![("Currency (manual)", "PLN")],
            Problem::NoRate("PLN".to_owned()),
        ),
        (
            vec![
                ("Match Manual Entries", ""),
                ("Marker Supplier (manual)", "Bolt-X"),
            ],
            Problem::NoVolumes,
        ),
        (
            vec![("Identifier (for match only)", "Broken")],
            Problem::VolumeError,
        ),
        (
            vec![("Identifier (for match only)", "Late")],
            Problem::VolumeError,
        ),
        (
            vec![("Invoicing", "weekly")],
            unclear("Invoicing", "weekly"),
        ),
        (
            vec![("Levels in € / %", "")],
            unclear("Levels in € / %", ""),
        ),
        (
            vec![("Growth level 1", "#REF!")],
            unclear("Growth level 1", "#REF!"),
        ),
    ] {
        let found = one(&changes)?;
        assert_eq!(found.app, Err(problem));
        assert!(found.differs());
        assert_eq!((found.first_difference(), found.effect()), (None, None));
    }
    Ok(())
}

#[test]
fn test_calculate_does_not_need_quarters_for_an_annual_condition() -> Result<()> {
    let found = one(&[
        ("Identifier (for match only)", "Late"),
        ("Invoicing", "annually"),
    ])?;
    let app = found.app.ok().context("not calculated")?;
    assert_eq!(app.quarters, ["0", "0", "0", "20"].map(number));
    Ok(())
}

#[test]
fn test_calculate_treats_missing_figures_as_nothing_bought() -> Result<()> {
    let found = one(&[("Identifier (for match only)", "Unknown")])?;
    let app = found.app.ok().context("not calculated")?;
    assert_eq!((app.estimate, app.value), (number("0"), number("0")));
    Ok(())
}

#[test]
fn test_calculate_names_the_first_step_that_differs() -> Result<()> {
    for (header, value, step) in [
        ("PV YE est. (curr.)", "700", Step::Estimate),
        ("Base 2026", "700", Step::Base),
        ("% Growth of PV", "0.5", Step::Growth),
        ("Reached Level", "", Step::Level),
        ("reached Level in %", "0.03", Step::Percent),
    ] {
        assert!(
            !one(&[(header, value)])?.differs(),
            "only the results count: {header}"
        );
        let found = one(&[(header, value), ("value considered (€)", "7")])?;
        assert_eq!(found.first_difference(), Some(step));
        assert_eq!(found.effect(), number("3"));
    }
    let value = one(&[("value considered (€)", "10.02")])?;
    assert_eq!(value.first_difference(), Some(Step::Value));
    assert!(!one(&[("value considered (€)", "10.01")])?.differs());
    // -0.5 USD
    let quarter = one(&[("To be invoiced Q2 (curr.)", "4.5")])?;
    assert_eq!(quarter.first_difference(), Some(Step::Quarters));
    assert_eq!(quarter.effect(), number("-0.25"));
    let error = one(&[("value considered (€)", "#REF!")])?;
    assert!(error.differs());
    assert_eq!(error.effect(), None);
    Ok(())
}

#[test]
fn test_calculate_uses_results_of_formulas_in_the_terms() -> Result<()> {
    let mut sheets = sheets(&[line(&[("Levels in € / %", "in %")])?]);
    let mut formula = |header, text: &str, value: i64| -> Result<()> {
        let at = u32::try_from(column(header)?)? + 1;
        let content = Content {
            value: Value::Number(Decimal::new(value, 2)),
            formula: Some(Formula::Own(text.to_owned())),
        };
        sheets[0].0.insert((4, at), content);
        Ok(())
    };
    formula("% Growth of PV", "Weights!$P$2", 30)?;
    formula("Growth level 1", "A1+1", 20)?;
    formula("Discount level 1", "75/2", 5)?;
    let found = run(&sheets)?.into_iter().next().context("no condition")?;
    let app = found.app.ok().context("not calculated")?;
    assert_eq!((app.growth, app.percent), (number("0.3"), number("0.05")));
    let taken = [Taken::Growth, Taken::Levels, Taken::Discounts];
    assert_eq!(found.taken, BTreeSet::from(taken));
    // The growth of another condition is not followed.
    let at = u32::try_from(column("% Growth of PV")?)? + 1;
    if let Some(cell) = sheets[0].0.get_mut(&(4, at)) {
        cell.formula = Some(Formula::Own("CM895".to_owned()));
    }
    let found = run(&sheets)?.into_iter().next().context("no condition")?;
    let app = found.app.ok().context("not calculated")?;
    assert_eq!(app.growth, number("0.25"));
    assert!(!found.taken.contains(&Taken::Growth));
    Ok(())
}

#[test]
fn test_calculate_names_a_missing_column() -> Result<()> {
    let mut sheets = sheets(&[line(&[])?]);
    let at = u32::try_from(column("Interpolation")?)? + 1;
    sheets[0].0.remove(&(3, at));
    let error = run(&sheets).err().context("no error")?;
    assert_eq!(
        error.to_string(),
        "the sheet has no column \"Interpolation\""
    );
    Ok(())
}

#[test]
fn test_calculate_knows_the_workbooks_quarter() -> Result<()> {
    let mut sheets = sheets(&[line(&[])?]);
    let quarter = |[conditions, figures, base, info]: &[Cells; 4]| {
        let sheets = CalculationSheets {
            conditions,
            figures,
            base,
            info,
        };
        calculate(&sheets).map(|found| found.quarter)
    };
    assert_eq!(quarter(&sheets)?, None);
    for (column, text) in [(1, "reporting Quarter"), (2, "Q3")] {
        let content = Content {
            value: Value::Text(text.to_owned()),
            formula: None,
        };
        sheets[0].0.insert((1, column), content);
    }
    assert_eq!(quarter(&sheets)?, Quarter::new(2026, 3));
    Ok(())
}

#[test]
fn test_calculate_tells_typed_results_from_calculated_ones() -> Result<()> {
    let mut sheets = sheets(&[line(&[])?]);
    let at = u32::try_from(column("Base 2026")?)? + 1;
    if let Some(cell) = sheets[0].0.get_mut(&(4, at)) {
        cell.formula = Some(Formula::Shared);
    }
    let found = run(&sheets)?.into_iter().next().context("no condition")?;
    let typed = [Step::Estimate, Step::Level, Step::Percent, Step::Value];
    assert_eq!(found.typed, BTreeSet::from(typed), "the growth is empty");
    Ok(())
}

#[test]
fn test_calculated_acceptance_covers_no_other_difference() -> Result<()> {
    let excel = |value| one(&[("value considered (€)", value)]);
    let accepted = excel("7")?.acceptance();
    assert_eq!(accepted.effect, number("3"), "without its sign");
    assert_eq!(accepted.members, BTreeSet::from(["W-1".to_owned()]));
    assert!(accepted.covers(&excel("7.5")?.acceptance()));
    assert!(!accepted.covers(&excel("6")?.acceptance()), "it grew");
    assert!(!accepted.covers(&excel("12")?.acceptance()), "it turned");
    assert!(!accepted.covers(&excel("#REF!")?.acceptance()));
    let unclear = one(&[("Invoicing", "weekly")])?.acceptance();
    assert_eq!(unclear.effect, None);
    assert!(!accepted.covers(&unclear) && unclear.covers(&unclear));
    let unnamed = one(&[("Condition ID", ""), ("value considered (€)", "7")])?;
    let member = "Acme: Bonus".to_owned();
    assert_eq!(unnamed.acceptance().members, BTreeSet::from([member]));
    Ok(())
}
