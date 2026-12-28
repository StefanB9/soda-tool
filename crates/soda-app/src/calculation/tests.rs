use std::collections::BTreeSet;

use anyhow::{Context, Result};
use rust_decimal::Decimal;
use soda_core::{Combined, Invoicing, Level, Problem, Results, Step, Taken, Terms, Unit};

use super::{
    words::{explanation, reason, steps, taken, terms},
    *,
};

pub(super) fn number(text: &str) -> Decimal {
    text.parse().unwrap_or_default()
}

fn results(value: &str) -> Results {
    Results {
        estimate: Some(number("1000")),
        base: Some(number("1000")),
        growth: None,
        level: Some(number("1")),
        percent: Some(number("0.02")),
        value: Some(number(value)),
        quarters: ["2", "4", "6", "8"].map(|text| Some(number(text))),
    }
}

fn rules() -> Terms {
    Terms {
        estimate: number("1000"),
        volumes: ["100", "200", "300", "400"].map(number),
        entered: [false; 4],
        last_year: number("800"),
        agreed: None,
        incremental: false,
        growth: None,
        levels_in: Unit::Amount,
        levels: vec![
            Level {
                from: Decimal::ZERO,
                discount: number("0.02"),
            },
            Level {
                from: number("2000"),
                discount: number("0.0325"),
            },
        ],
        discount_in: Unit::Percent,
        interpolated: false,
        combined: None,
        invoicing: Invoicing::Quarterly,
        signed: true,
    }
}

/// A condition worth 20 € for the app and `excel` for Excel.
pub(super) fn condition(id: &str, excel: &str) -> Calculated {
    Calculated {
        row: 4,
        id: id.to_owned(),
        supplier: "Acme".to_owned(),
        description: "Bonus".to_owned(),
        currency: "EUR".to_owned(),
        rate: Some(Decimal::ONE),
        terms: Some(rules()),
        app: Ok(results("20")),
        excel: results(excel),
        taken: BTreeSet::new(),
        capped: false,
        typed: BTreeSet::new(),
    }
}

fn unclear(problem: Problem) -> Calculated {
    Calculated {
        app: Err(problem),
        ..condition("W-9", "0")
    }
}

fn list(
    quarter: u8,
    conditions: Vec<Calculated>,
    accepted: Vec<Accepted>,
) -> Result<CalculationList> {
    let calculation = Calculation {
        quarter: Quarter::new(2026, quarter),
        conditions,
        ..Calculation::default()
    };
    let today = Quarter::new(2027, 1).context("a valid quarter")?;
    Ok(CalculationList::new(
        calculation,
        today,
        accepted,
        Recorded::default(),
    ))
}

#[test]
fn test_calculation_list_shows_the_largest_difference_first() -> Result<()> {
    let mut broken = condition("W-5", "0");
    broken.excel.value = None;
    let conditions = vec![
        condition("W-1", "20"),
        condition("W-2", "19"),
        unclear(Problem::NoVolumes),
        condition("W-3", "50"),
        broken,
    ];
    let mut list = list(3, conditions, Vec::new())?;
    let ids = |list: &CalculationList| {
        CalculationTab::ALL.map(|tab| {
            let shown = list.shown(tab).into_iter();
            let ids = shown.filter_map(|index| list.get(index).map(|found| found.id.clone()));
            ids.collect::<Vec<_>>().join(" ")
        })
    };
    assert_eq!(ids(&list), ["W-5 W-3 W-2", "W-9", "", "W-1"]);
    let index = *list
        .shown(CalculationTab::Different)
        .get(1)
        .context("W-3")?;
    assert_eq!(list.acceptance(index, " ", 5), None, "a reason is needed");
    let accepted = list.acceptance(index, " agreed ", 5).context("accepted")?;
    assert_eq!((accepted.reason.as_str(), accepted.day), ("agreed", 5));
    list.set_accepted(vec![accepted]);
    assert_eq!(ids(&list), ["W-5 W-2", "W-9", "W-3", "W-1"]);
    Ok(())
}

#[test]
fn test_calculation_list_does_not_accept_what_agrees() -> Result<()> {
    let list = list(3, vec![condition("W-1", "20")], Vec::new())?;
    assert_eq!(list.acceptance(0, "fine", 5), None);
    Ok(())
}

#[test]
fn test_calculation_list_brings_a_difference_back() -> Result<()> {
    let old = list(3, vec![condition("W-1", "25")], Vec::new())?
        .acceptance(0, "agreed", 5)
        .context("accepted")?;
    for (quarter, excel, expected) in [
        (3, "24", "accepted"),
        (3, "26", "worse"),
        (4, "25", "before"),
        (2, "25", "new"),
        (3, "15", "new"),
    ] {
        let list = list(quarter, vec![condition("W-1", excel)], vec![old.clone()])?;
        let standing = match list.standing(list.get(0).context("W-1")?) {
            Standing::New => "new",
            Standing::Before(_) => "before",
            Standing::Worse(_) => "worse",
            Standing::Accepted(_) => "accepted",
        };
        assert_eq!(standing, expected, "Q{quarter}, {excel}");
    }
    Ok(())
}

#[test]
fn test_reason_names_the_first_step() {
    assert_eq!(reason(&condition("W-1", "20")), "");
    let mut typed = condition("W-1", "30");
    typed.excel.base = Some(number("1500"));
    assert_eq!(reason(&typed), "Different base");
    typed.typed.insert(Step::Base);
    assert_eq!(reason(&typed), "Base typed in by hand");
    assert!(explanation(&typed).contains("Base"));
    let mut capped = condition("W-1", "30");
    capped.capped = true;
    assert_eq!(reason(&capped), "Maximum reached");
    assert!(explanation(&capped).contains("maximum"));
    let mut error = condition("W-1", "0");
    error.excel.value = None;
    assert_eq!(reason(&error), "Excel shows an error");
    for (problem, words) in [
        (Problem::NoRate("CHF".to_owned()), "No exchange rate"),
        (Problem::NoVolumes, "Supplier not in Base Data"),
        (Problem::VolumeError, "Its purchases show an error"),
        (
            Problem::Unclear {
                column: "Invoicing".to_owned(),
                shows: "weekly".to_owned(),
            },
            "Unclear entry",
        ),
        (
            Problem::Partner("W-7".to_owned()),
            "Another condition is missing",
        ),
        (Problem::LevelCount, "Shared levels do not fit"),
    ] {
        let found = unclear(problem);
        assert_eq!(reason(&found), words);
        assert_ne!(explanation(&found), "");
    }
}

#[test]
fn test_steps_show_both_results() -> Result<()> {
    let mut found = condition("W-1", "30");
    found.excel.growth = Some(number("0.125"));
    found.excel.quarters[1] = None;
    let lines = steps(&found);
    let line = |name: &str| {
        let line = lines.iter().find(|line| line.name == name);
        line.map(|line| (line.app.as_str(), line.excel.as_str()))
            .with_context(|| format!("no step {name}"))
    };
    assert_eq!(line("Expected purchases")?, ("1,000.00", "1,000.00"));
    assert_eq!(line("Growth")?, ("–", "12.5%"));
    assert_eq!(line("Level reached")?, ("1 of 2", "1 of 2"));
    assert_eq!(line("Percentage")?, ("2%", "2%"));
    assert_eq!(line("Value in €")?, ("20.00", "30.00"));
    assert_eq!(line("To invoice Q2")?, ("4.00", "–"));
    // A step neither has is left out.
    assert!(
        steps(&condition("W-1", "30"))
            .iter()
            .all(|line| line.name != "Growth")
    );
    let failed = steps(&unclear(Problem::NoVolumes));
    assert!(failed.iter().all(|line| line.app == "–"));
    Ok(())
}

#[test]
fn test_terms_say_what_was_agreed() {
    assert_eq!(
        terms(&rules()),
        [
            "Invoiced every quarter",
            "2% from 0.00",
            "3.25% from 2,000.00",
            "Purchases: Q1 100.00, Q2 200.00, Q3 300.00, Q4 400.00",
        ]
    );
    let other = Terms {
        agreed: Some(number("600")),
        incremental: true,
        levels_in: Unit::Percent,
        levels: vec![Level {
            from: number("0.05"),
            discount: number("500"),
        }],
        discount_in: Unit::Amount,
        interpolated: true,
        invoicing: Invoicing::OneOff(Some(3)),
        signed: false,
        ..rules()
    };
    assert_eq!(
        terms(&other),
        [
            "Invoiced once, in Q3",
            "Not signed, so nothing is invoiced yet",
            "Only purchases above 600.00 count",
            "500.00 from 5% growth",
        ]
    );
    let shared = Terms {
        combined: Some(Combined {
            volume: number("5000"),
            last_year: number("4000"),
        }),
        ..rules()
    };
    let combined = "Combined purchases: 5,000.00, last year 4,000.00".to_owned();
    assert!(terms(&shared).contains(&combined));
    let growing = Terms {
        agreed: Some(number("900")),
        levels_in: Unit::Percent,
        interpolated: true,
        invoicing: Invoicing::OneOff(None),
        ..rules()
    };
    let lines = terms(&growing);
    assert!(lines.contains(&"Invoiced once, but the date is missing".to_owned()));
    assert!(lines.contains(&"Growth is measured on 900.00".to_owned()));
    assert!(lines.contains(&"The percentage rises evenly between the levels".to_owned()));
}

#[test]
fn test_taken_names_what_excel_calculated() {
    let mut found = condition("W-1", "20");
    assert_eq!(taken(&found), None);
    found.taken = BTreeSet::from([Taken::Growth, Taken::Discounts]);
    let text = taken(&found).unwrap_or_default();
    assert!(text.ends_with(": growth, discounts."), "{text}");
}
