use proptest::prelude::*;

use super::*;

fn number(text: &str) -> Decimal {
    text.parse().unwrap_or_default()
}

fn levels(levels: &[(&str, &str)]) -> Vec<Level> {
    levels
        .iter()
        .map(|(from, discount)| Level {
            from: number(from),
            discount: number(discount),
        })
        .collect()
}

/// 1000 a year at 2% from the first euro, invoiced quarterly.
fn flat() -> Terms {
    Terms {
        estimate: number("1000"),
        volumes: ["100", "200", "300", "50"].map(number),
        entered: [false; 4],
        last_year: number("800"),
        agreed: None,
        incremental: false,
        growth: None,
        levels_in: Unit::Amount,
        levels: levels(&[("0", "0.02")]),
        discount_in: Unit::Percent,
        interpolated: false,
        combined: None,
        invoicing: Invoicing::Quarterly,
        signed: true,
    }
}

#[test]
fn test_worth_applies_a_percentage_to_year_and_quarters() {
    let worth = flat().worth();
    assert_eq!(worth.base, number("1000"));
    assert_eq!((worth.level, worth.growth), (Some(1), None));
    assert_eq!(worth.percent, Some(number("0.02")));
    assert_eq!(worth.value, number("20"));
    assert_eq!(worth.quarters, ["2", "4", "6", "1"].map(number));
}

#[test]
fn test_worth_reaches_the_highest_level_at_or_below_the_base() {
    let steps = levels(&[("900", "0.01"), ("1000", "0.02"), ("1100", "0.03")]);
    for (estimate, level, value) in [
        ("899.99", None, "0"),
        ("900", Some(1), "9"),
        ("1000", Some(2), "20"),
        // Excel rounds the base up before it looks for the level.
        ("999.99999999", Some(2), "19.9999999998"),
        ("5000", Some(3), "150"),
    ] {
        let terms = Terms {
            estimate: number(estimate),
            levels: steps.clone(),
            ..flat()
        };
        let worth = terms.worth();
        assert_eq!((worth.level, worth.value), (level, number(value)));
    }
}

#[test]
fn test_worth_without_a_level_invoices_nothing() {
    let terms = Terms {
        levels: levels(&[("2000", "0.02")]),
        ..flat()
    };
    let worth = terms.worth();
    assert_eq!(worth.percent, None);
    assert_eq!(worth.quarters, [Decimal::ZERO; 4]);
}

#[test]
fn test_worth_measures_growth_on_the_agreed_or_last_years_volume() {
    let growing = Terms {
        levels_in: Unit::Percent,
        levels: levels(&[("0", "0.01"), ("0.2", "0.03")]),
        ..flat()
    };
    let worth = growing.worth();
    assert_eq!(worth.growth, Some(number("0.25")));
    assert_eq!((worth.level, worth.value), (Some(2), number("30")));
    let agreed = Terms {
        agreed: Some(number("1000")),
        ..growing.clone()
    };
    assert_eq!(agreed.worth().growth, Some(Decimal::ZERO));
    assert_eq!(agreed.worth().value, number("10"));
    let given = Terms {
        growth: Some(number("-0.5")),
        ..growing.clone()
    };
    assert_eq!(given.worth().level, None, "a growth from elsewhere counts");
    let new = Terms {
        last_year: Decimal::ZERO,
        ..growing
    };
    let worth = new.worth();
    assert_eq!((worth.growth, worth.level), (None, None));
}

#[test]
fn test_worth_counts_only_the_increment() {
    let terms = Terms {
        agreed: Some(number("600")),
        incremental: true,
        ..flat()
    };
    let worth = terms.worth();
    assert_eq!((worth.base, worth.value), (number("400"), number("8")));
    let growing = Terms {
        agreed: Some(number("800")),
        levels_in: Unit::Percent,
        levels: levels(&[("0.25", "0.1")]),
        ..terms
    };
    assert_eq!(growing.worth().growth, Some(number("0.25")));
    assert_eq!(growing.worth().value, number("20"));
}

#[test]
fn test_worth_interpolates_between_two_levels() {
    let terms = Terms {
        levels: levels(&[("500", "0.01"), ("1500", "0.02"), ("2000", "0.05")]),
        interpolated: true,
        ..flat()
    };
    assert_eq!(terms.worth().percent, Some(number("0.015")));
    let third = Terms {
        estimate: number("833.3333"),
        ..terms.clone()
    };
    let percent = third.worth().percent;
    assert_eq!(percent, Some(number("0.0133")), "four decimals");
    let highest = Terms {
        estimate: number("9000"),
        ..terms.clone()
    };
    assert_eq!(highest.worth().percent, Some(number("0.05")));
    let growing = Terms {
        levels_in: Unit::Percent,
        levels: levels(&[("0.2", "0.01"), ("0.3", "0.02")]),
        ..terms
    };
    assert_eq!(growing.worth().percent, Some(number("0.015")));
}

#[test]
fn test_worth_takes_the_level_from_the_combined_volume() {
    let shared = Terms {
        levels: levels(&[("1000", "0.01"), ("3000", "0.03")]),
        interpolated: true,
        combined: Some(Combined {
            volume: number("2000"),
            last_year: number("1600"),
        }),
        estimate: number("100"),
        ..flat()
    };
    let worth = shared.worth();
    assert_eq!((worth.base, worth.level), (number("100"), Some(1)));
    assert_eq!(worth.percent, Some(number("0.02")), "interpolated once");
    assert_eq!(worth.value, number("2"));
    let growing = Terms {
        levels_in: Unit::Percent,
        levels: levels(&[("0.25", "0.05")]),
        // The combined volumes already use what was agreed.
        agreed: Some(number("9")),
        ..shared
    };
    let worth = growing.worth();
    assert_eq!(worth.growth, Some(number("0.25")));
    assert_eq!(worth.value, number("5"));
}

#[test]
fn test_worth_gives_a_fixed_amount() {
    let fixed = Terms {
        levels: levels(&[("0", "400"), ("900", "500")]),
        discount_in: Unit::Amount,
        interpolated: true,
        ..flat()
    };
    let worth = fixed.worth();
    assert_eq!((worth.percent, worth.value), (None, number("500")));
    assert_eq!(worth.quarters, [number("125"); 4]);
}

#[test]
fn test_worth_invoices_at_the_agreed_times() {
    for (invoicing, percent, fixed) in [
        (
            Invoicing::BiAnnually,
            ["0", "6", "0", "7"],
            ["0", "10", "0", "10"],
        ),
        (
            Invoicing::Annually,
            ["0", "0", "0", "20"],
            ["0", "0", "0", "20"],
        ),
        (
            Invoicing::OneOff(Some(3)),
            ["0", "0", "20", "0"],
            ["0", "0", "20", "0"],
        ),
        (
            Invoicing::OneOff(None),
            ["0", "0", "0", "0"],
            ["0", "0", "0", "0"],
        ),
    ] {
        let terms = Terms {
            invoicing,
            ..flat()
        };
        assert_eq!(terms.worth().quarters, percent.map(number));
        let amount = Terms {
            levels: levels(&[("0", "20")]),
            discount_in: Unit::Amount,
            ..terms
        };
        assert_eq!(amount.worth().quarters, fixed.map(number));
    }
}

#[test]
fn test_worth_of_an_unsigned_condition_is_not_invoiced() {
    let terms = Terms {
        signed: false,
        ..flat()
    };
    let worth = terms.worth();
    assert_eq!(worth.value, number("20"));
    assert_eq!(worth.quarters, [Decimal::ZERO; 4]);
}

/// Rising levels with rising percentages.
fn rising() -> impl Strategy<Value = Vec<Level>> {
    prop::collection::vec((1_i64..100_000, 1_i64..100), 1..6).prop_map(|steps| {
        let (mut from, mut discount) = (Decimal::ZERO, Decimal::ZERO);
        steps
            .into_iter()
            .map(|(more, percent)| {
                from += Decimal::from(more);
                discount += Decimal::new(percent, DIGITS);
                Level { from, discount }
            })
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_worth_never_falls_when_more_is_bought(
        levels in rising(),
        less in 0_i64..50_000_000,
        more in 0_i64..50_000_000,
        interpolated: bool,
    ) {
        let bought = |cents: i64| Terms {
            estimate: Decimal::new(cents, 2),
            levels: levels.clone(),
            interpolated,
            ..flat()
        }
        .worth();
        let (before, after) = (bought(less), bought(less + more));
        prop_assert!(before.level <= after.level);
        prop_assert!(before.percent.unwrap_or_default() <= after.percent.unwrap_or_default());
        prop_assert!(before.value <= after.value);
    }

    #[test]
    fn test_worth_stays_between_its_level_and_the_next(
        levels in rising(),
        cents in 0_i64..50_000_000,
    ) {
        let worth = Terms {
            estimate: Decimal::new(cents, 2),
            levels: levels.clone(),
            interpolated: true,
            ..flat()
        }
        .worth();
        if let (Some(level), Some(percent)) = (worth.level, worth.percent) {
            let reached = levels.get(level - 1).map(|level| level.discount);
            prop_assert!(reached.is_some_and(|reached| reached <= percent));
            if let Some(next) = levels.get(level) {
                prop_assert!(percent <= next.discount);
            }
        }
    }

    #[test]
    fn test_worth_splits_a_fixed_amount_completely(cents in 0_i64..1_000_000_000, kind in 0_u8..7) {
        let invoicing = match kind {
            0 => Invoicing::Quarterly,
            1 => Invoicing::BiAnnually,
            2 => Invoicing::Annually,
            quarter => Invoicing::OneOff(Some(quarter - 2)),
        };
        let value = Decimal::new(cents, 2);
        let worth = Terms {
            levels: vec![Level { from: Decimal::ZERO, discount: value }],
            discount_in: Unit::Amount,
            invoicing,
            ..flat()
        }
        .worth();
        prop_assert_eq!(worth.quarters.iter().sum::<Decimal>(), value);
    }
}
