//! Tests of the accruals.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use proptest::prelude::*;

use super::*;
use crate::{
    calculate::{Agreements, Level, Problem, Results, Terms},
    output::{
        Period, items,
        tests::{book, line},
    },
    quarter::Quarter,
};

fn number(text: &str) -> Decimal {
    text.parse().unwrap_or_default()
}

/// 1% from 0 and 2% from 900, paid once a year, on 200 a quarter and 1000
/// expected.
fn terms() -> Terms {
    Terms {
        estimate: number("1000"),
        volumes: [number("200"), number("200"), number("200"), number("0")],
        entered: [false; 4],
        last_year: number("800"),
        agreed: None,
        incremental: false,
        growth: None,
        levels_in: Unit::Amount,
        levels: vec![
            Level {
                from: number("0"),
                discount: number("0.01"),
            },
            Level {
                from: number("900"),
                discount: number("0.02"),
            },
        ],
        discount_in: Unit::Percent,
        interpolated: false,
        combined: None,
        invoicing: Invoicing::Annually,
        signed: true,
    }
}

/// Fixed amounts from these volumes on.
fn fixed(levels: &[(&str, &str)]) -> Terms {
    Terms {
        discount_in: Unit::Amount,
        levels: levels
            .iter()
            .map(|(from, discount)| Level {
                from: number(from),
                discount: number(discount),
            })
            .collect(),
        ..terms()
    }
}

/// The condition at this rate, as Excel and the app calculate it.
fn calculated(terms: &Terms, rate: &str) -> Calculation {
    let rate = number(rate);
    let worth = terms.worth();
    let results = Results {
        percent: worth.percent,
        value: worth.value.checked_div(rate),
        ..Results::default()
    };
    Calculation {
        quarter: Quarter::new(2026, 3),
        conditions: vec![Calculated {
            row: 4,
            id: "W-1".to_owned(),
            supplier: "Acme".to_owned(),
            description: String::new(),
            currency: "EUR".to_owned(),
            rate: Some(rate),
            terms: Some(terms.clone()),
            app: Ok(results.clone()),
            excel: results,
            taken: BTreeSet::default(),
            capped: false,
            typed: BTreeSet::default(),
        }],
        rates: BTreeMap::new(),
        linked: Vec::new(),
    }
}

/// What is earned up to a month of 2026 under IFRS and HGB.
fn up_to(calculation: &Calculation, period: Option<Period>, month: u8) -> Result<Earned> {
    let month = Month::new(2026, month).context("a valid month")?;
    let agreements = Agreements::default();
    let so_far = calculation.so_far(month.quarter()).with(&agreements);
    let year = calculation.conditions.first().context("no condition")?;
    let so_far = so_far.first().context("no condition")?;
    Ok(earned(year, so_far, period, month, true))
}

fn check(earned: Earned, ifrs: &str, hgb: &str) {
    let rounded = |amount: Option<Decimal>| amount.map(|amount| amount.round_dp(6).normalize());
    assert_eq!(rounded(earned.ifrs), Some(number(ifrs).normalize()), "IFRS");
    assert_eq!(rounded(earned.hgb), Some(number(hgb).normalize()), "HGB");
}

#[test]
fn test_earned_percentage_expects_the_level_under_ifrs_only() -> Result<()> {
    // 2% of 600 is expected; 600 has reached 1% so far.
    check(up_to(&calculated(&terms(), "1"), None, 9)?, "12", "6");
    check(up_to(&calculated(&terms(), "2"), None, 9)?, "6", "3");
    check(up_to(&calculated(&terms(), "1"), None, 6)?, "8", "4");
    Ok(())
}

#[test]
fn test_earned_growth_bonus_counts_under_hgb_once_it_is_reached() -> Result<()> {
    let growing = Terms {
        levels_in: Unit::Percent,
        levels: vec![Level {
            from: number("0.1"),
            discount: number("0.02"),
        }],
        // Typed for the whole year, so it says nothing about today.
        growth: Some(number("0.25")),
        ..terms()
    };
    check(up_to(&calculated(&growing, "1"), None, 9)?, "12", "0");
    let ahead = Terms {
        last_year: number("500"),
        ..growing
    };
    check(up_to(&calculated(&ahead, "1"), None, 9)?, "12", "12");
    Ok(())
}

#[test]
fn test_earned_incremental_bonus_is_spread_by_purchases() -> Result<()> {
    let more = Terms {
        incremental: true,
        agreed: Some(number("800")),
        levels: vec![Level {
            from: number("0"),
            discount: number("0.1"),
        }],
        ..terms()
    };
    // 10% of the 200 above 800, of which 600 of 1000 are bought.
    check(up_to(&calculated(&more, "1"), None, 9)?, "12", "0");
    let ahead = Terms {
        agreed: Some(number("500")),
        ..more
    };
    check(up_to(&calculated(&ahead, "1"), None, 9)?, "30", "10");
    Ok(())
}

#[test]
fn test_earned_fixed_amount_is_spread_over_the_year() -> Result<()> {
    let always = calculated(&fixed(&[("0", "120")]), "1");
    check(up_to(&always, None, 9)?, "90", "90");
    check(up_to(&always, None, 2)?, "20", "20");
    let expected = calculated(&fixed(&[("0", "60"), ("900", "120")]), "1");
    check(up_to(&expected, None, 9)?, "90", "45");
    let missed = calculated(&fixed(&[("2000", "120")]), "1");
    check(up_to(&missed, None, 9)?, "0", "0");
    Ok(())
}

#[test]
fn test_earned_one_off_is_spread_over_its_period() -> Result<()> {
    let once = Terms {
        invoicing: Invoicing::OneOff(Some(3)),
        ..fixed(&[("0", "120")])
    };
    let once = calculated(&once, "1");
    let period = |text| Period::parse(text).context("a valid period");
    for (text, month, amount) in [
        ("0107202631122026", 9, "60"),
        ("0107202630092026", 9, "120"),
        ("0110202631122026", 9, "0"),
        ("0112202531032026", 1, "60"),
        ("0112202531032026", 9, "120"),
    ] {
        check(up_to(&once, Some(period(text)?), month)?, amount, amount);
    }
    let unknown = up_to(&once, None, 9)?;
    assert_eq!((unknown.ifrs, unknown.hgb), (None, None));
    Ok(())
}

#[test]
fn test_earned_is_unknown_without_a_result() -> Result<()> {
    let mut broken = calculated(&terms(), "1");
    for condition in &mut broken.conditions {
        condition.excel.value = None;
        condition.app = Err(Problem::NoRate("EUR".to_owned()));
    }
    let unknown = up_to(&broken, None, 9)?;
    assert_eq!((unknown.ifrs, unknown.hgb), (None, None));
    Ok(())
}

/// The terms with these purchases a quarter.
fn bought_in(volumes: [&str; 4]) -> Terms {
    Terms {
        volumes: volumes.map(number),
        ..terms()
    }
}

#[test]
fn test_missing_purchases_are_estimated_under_ifrs_only() -> Result<()> {
    // 2% of the 1000 expected; every empty quarter counts as 250 of them.
    for (volumes, month, ifrs, hgb) in [
        (["0", "0", "0", "0"], 9, "15", "0"),
        (["200", "0", "0", "0"], 9, "14", "2"),
        (["200", "200", "0", "0"], 9, "13", "4"),
        (["200", "200", "0", "0"], 6, "8", "4"),
        // Never more than the year.
        (["900", "0", "0", "0"], 9, "20", "18"),
        // More than expected was bought; nothing is taken away.
        (["1100", "0", "0", "0"], 9, "22", "22"),
        // A quarter before others with purchases was really empty.
        (["0", "200", "200", "0"], 9, "8", "4"),
        (["0", "200", "0", "0"], 3, "0", "0"),
    ] {
        let found = up_to(&calculated(&bought_in(volumes), "1"), None, month)?;
        check(found, ifrs, hgb);
    }
    Ok(())
}

#[test]
fn test_missing_purchases_say_since_when() -> Result<()> {
    let year = |terms: &Terms| calculated(terms, "2").conditions;
    let quarter = |number| Quarter::new(2026, number).context("a quarter");
    let find = |terms: &Terms| -> Result<Option<Missing>> {
        let conditions = year(terms);
        let condition = conditions.first().context("no condition")?;
        Ok(missing(condition, quarter(3)?))
    };
    let found = find(&bought_in(["200", "0", "0", "0"]))?.context("Q2 is missing")?;
    // 500 of 1000 are estimated, worth 20 pounds a year, at 2 for a euro.
    assert_eq!((found.since, found.amount), (quarter(2)?, number("5")));
    assert_eq!(find(&terms())?, None);
    let none = |entered| Terms {
        entered,
        ..bought_in(["200", "0", "0", "0"])
    };
    let checked = find(&none([true, true, false, false]))?.context("Q3 is missing")?;
    assert_eq!(checked.since, quarter(3)?, "0 was entered for Q2");
    assert_eq!(find(&none([true; 4]))?, None, "0 is no missing report");
    let earned = up_to(&calculated(&none([true; 4]), "1"), None, 9)?;
    check(earned, "4", "2");
    let without_base = Terms {
        estimate: Decimal::ZERO,
        ..bought_in(["0", "0", "0", "0"])
    };
    assert_eq!(find(&without_base)?, None);
    let fixed = Terms {
        volumes: [Decimal::ZERO; 4],
        ..fixed(&[("0", "120")])
    };
    assert_eq!(find(&fixed)?, None, "it does not depend on purchases");
    Ok(())
}

#[test]
fn test_month_knows_its_quarter() -> Result<()> {
    let last = Month::new(2026, 12).context("December")?;
    assert_eq!(Some(last.quarter()), Quarter::new(2026, 4));
    assert_eq!((Month::new(2026, 0), Month::new(2026, 13)), (None, None));
    Ok(())
}

#[test]
fn test_accruals_take_off_what_was_invoiced() -> Result<()> {
    let sheet = |changes| line(changes);
    let book = book(&[
        sheet(&[
            ("Actually invoiced (curr.) Q1", "2"),
            ("Actually invoiced (curr.) Q2", "2"),
        ]),
        sheet(&[("Condition ID", "W-2")]),
    ])?;
    let mut calculation = calculated(&terms(), "2");
    for condition in &mut calculation.conditions {
        condition.terms = condition.terms.take().map(|terms| Terms {
            signed: false,
            ..terms
        });
    }
    let month = Month::new(2026, 9).context("September")?;
    let so_far = calculation.so_far(month.quarter());
    let items = items(&book, month.quarter(), &[], &BTreeSet::default());
    let found = accruals(
        &book,
        &calculation.conditions,
        &so_far.conditions,
        &items,
        month,
        &BTreeSet::new(),
    );
    // W-2 is not calculated, so nothing can be said about it.
    let [only] = found.as_slice() else {
        anyhow::bail!("{found:?}");
    };
    assert_eq!(
        (only.condition, only.signed, only.invoiced),
        (0, false, number("2"))
    );
    // 20 pounds are due in Q3, at 2 for a euro.
    assert_eq!(only.due, Some(number("10")));
    check(only.open(), "4", "1");
    let first = Month::new(2026, 3).context("March")?;
    let so_far = calculation.so_far(first.quarter());
    let found = accruals(
        &book,
        &calculation.conditions,
        &so_far.conditions,
        &items,
        first,
        &BTreeSet::new(),
    );
    let only = found.first().context("nothing")?;
    assert_eq!(only.invoiced, number("1"), "Q2 is later");
    assert_eq!(only.due, Some(Decimal::ZERO));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_earned_never_exceeds_the_year(
        volumes in prop::array::uniform4(prop_oneof![Just(0), 0_u32..1_000_000]),
        from in 0_u32..4_000_000,
        month in 1_u8..=12,
    ) {
        let volumes = volumes.map(Decimal::from);
        let estimate: Decimal = volumes.iter().sum();
        let terms = Terms {
            estimate,
            volumes,
            levels: vec![
                Level { from: Decimal::ZERO, discount: number("0.01") },
                Level { from: from.into(), discount: number("0.02") },
            ],
            ..terms()
        };
        let calculation = calculated(&terms, "1");
        let earned = up_to(&calculation, None, month)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let (ifrs, hgb) = (earned.ifrs.unwrap_or_default(), earned.hgb.unwrap_or_default());
        let cent = Decimal::new(1, 6);
        prop_assert!(hgb >= Decimal::ZERO && hgb <= ifrs + cent, "{hgb} and {ifrs}");
        prop_assert!(ifrs <= terms.worth().value + cent);
    }
}
