use anyhow::{Context, Result};
use proptest::prelude::*;

use super::*;
use crate::{
    Quarter,
    calculate::{Invoicing, Level, Problem, Results, Taken, Terms, Unit, results},
};

fn number(text: &str) -> Decimal {
    text.parse().unwrap_or_default()
}

/// A condition of 1% from 1000 and 2% from 2000, invoiced annually.
fn condition(id: &str, currency: &str, estimate: &str) -> Calculated {
    let level = |from, discount| Level {
        from: number(from),
        discount: number(discount),
    };
    let terms = Terms {
        estimate: number(estimate),
        volumes: [Decimal::ZERO; 4],
        entered: [false; 4],
        last_year: number("500"),
        agreed: None,
        incremental: false,
        growth: None,
        levels_in: Unit::Amount,
        levels: vec![level("1000", "0.01"), level("2000", "0.02")],
        discount_in: Unit::Percent,
        interpolated: false,
        combined: None,
        invoicing: Invoicing::Annually,
        signed: true,
    };
    let rate = rates().get(currency).copied().unwrap_or(Decimal::ONE);
    Calculated {
        row: 4,
        id: id.to_owned(),
        supplier: "Acme".to_owned(),
        description: "Bonus".to_owned(),
        currency: currency.to_owned(),
        rate: Some(rate),
        app: Ok(results(&terms, rate)),
        terms: Some(terms),
        excel: Results::default(),
        taken: BTreeSet::from([Taken::Levels, Taken::Discounts]),
        capped: false,
        typed: BTreeSet::new(),
    }
}

fn rates() -> std::collections::BTreeMap<String, Decimal> {
    [("EUR", "1"), ("USD", "2")]
        .map(|(currency, rate)| (currency.to_owned(), number(rate)))
        .into()
}

fn fixed(id: &str, amount: &str, invoicing: Invoicing) -> Calculated {
    let mut found = condition(id, "EUR", "0");
    if let Some(terms) = &mut found.terms {
        terms.levels = vec![Level {
            from: Decimal::ZERO,
            discount: number(amount),
        }];
        terms.discount_in = Unit::Amount;
        terms.invoicing = invoicing;
        found.app = Ok(results(terms, Decimal::ONE));
    }
    found
}

fn members(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(ToString::to_string).collect()
}

fn calculation(conditions: Vec<Calculated>) -> Calculation {
    Calculation {
        conditions,
        rates: rates(),
        ..Calculation::default()
    }
}

fn group(ids: &[&str], currency: &str, levels: &[&str]) -> Agreements {
    Agreements {
        groups: vec![LevelGroup {
            members: members(ids),
            currency: currency.to_owned(),
            levels: levels.iter().map(|level| number(level)).collect(),
        }],
        ..Agreements::default()
    }
}

fn maximum(ids: &[&str], currency: &str, amount: &str) -> Agreements {
    Agreements {
        maximums: vec![Maximum {
            members: members(ids),
            currency: currency.to_owned(),
            amount: number(amount),
        }],
        ..Agreements::default()
    }
}

/// The yearly value and the amounts to be invoiced of every condition.
fn values(found: &[Calculated]) -> Result<Vec<(Decimal, [Decimal; 4])>> {
    let amounts = found.iter().map(|one| {
        let app = one.app.as_ref().ok()?;
        Some((
            app.value?.normalize(),
            app.quarters.map(Option::unwrap_or_default),
        ))
    });
    amounts.collect::<Option<_>>().context("a missing result")
}

#[test]
fn test_with_gives_a_group_the_level_of_its_combined_volume() -> Result<()> {
    let conditions = vec![
        condition("W-1", "EUR", "900"),
        condition("W-2", "USD", "1200"),
        condition("W-3", "EUR", "900"),
    ];
    // 900 EUR and 1200 USD are 3000 USD.
    let agreed = group(&["W-1", "W-2"], "USD", &["1500", "3000"]);
    let found = calculation(conditions).with(&agreed);
    let values: Vec<Decimal> = values(&found)?
        .into_iter()
        .map(|(value, _)| value)
        .collect();
    assert_eq!(values, [number("18"), number("12"), Decimal::ZERO]);
    let first = found.first().context("W-1")?;
    let combined = first.terms.as_ref().and_then(|terms| terms.combined);
    let combined = combined.context("no combined volume")?;
    assert_eq!(combined.volume, number("3000"));
    assert_eq!(combined.last_year, number("1500"));
    assert_eq!(first.taken, BTreeSet::from([Taken::Discounts]));
    Ok(())
}

#[test]
fn test_with_converts_last_year_at_its_own_rate() {
    let mut calculation = calculation(vec![
        condition("W-1", "EUR", "900"),
        condition("W-2", "USD", "1200"),
    ]);
    calculation.quarter = Quarter::new(2026, 3);
    let combined = |currency: &str, rates: &[(u16, &str, &str)]| {
        let mut agreed = group(&["W-1", "W-2"], currency, &["1500", "3000"]);
        let rates = rates.iter().map(|(year, currency, rate)| YearRate {
            year: *year,
            currency: (*currency).to_owned(),
            rate: number(rate),
        });
        agreed.rates = rates.collect();
        let found = calculation.with(&agreed);
        let combined = found.first().and_then(|one| one.terms.as_ref()?.combined);
        combined.map(|one| (one.volume.normalize(), one.last_year.normalize()))
    };
    let both = |volume, last_year| Some((number(volume), number(last_year)));
    let last_year = (2025, "USD", "1.25");
    // 500 EUR and 500 USD; this year's volumes keep this year's rate of 2.
    assert_eq!(combined("EUR", &[last_year]), both("1500", "900"));
    assert_eq!(combined("USD", &[last_year]), both("3000", "1125"));
    // Without last year's rate, this year's counts.
    let others = [(2024, "USD", "5"), (2026, "USD", "5"), (2025, "GBP", "5")];
    assert_eq!(combined("EUR", &others), both("1500", "750"));
}

#[test]
fn test_with_refuses_an_incomplete_group() {
    let mut broken = condition("W-2", "EUR", "1");
    broken.app = Err(Problem::VolumeError);
    broken.terms = None;
    let conditions = vec![condition("W-1", "EUR", "5000"), broken];
    let problems = |agreed: &Agreements| {
        let found = calculation(conditions.clone()).with(agreed);
        found
            .into_iter()
            .map(|one| one.app.err())
            .collect::<Vec<_>>()
    };
    let partner = |id: &str| Some(Problem::Partner(id.to_owned()));
    let own = Some(Problem::VolumeError);
    let levels = ["1", "2"];
    let agreed = group(&["W-1", "W-2"], "EUR", &levels);
    assert_eq!(problems(&agreed), [partner("W-2"), own.clone()]);
    let agreed = group(&["W-1", "W-8"], "EUR", &levels);
    assert_eq!(problems(&agreed), [partner("W-8"), own.clone()]);
    let agreed = group(&["W-1"], "EUR", &["1"]);
    assert_eq!(problems(&agreed), [Some(Problem::LevelCount), own.clone()]);
    let agreed = group(&["W-1"], "CHF", &levels);
    let no_rate = Some(Problem::NoRate("CHF".to_owned()));
    assert_eq!(problems(&agreed), [no_rate, own.clone()]);
    let agreed = maximum(&["W-1", "W-2"], "EUR", "5");
    assert_eq!(problems(&agreed), [partner("W-2"), own]);
}

#[test]
fn test_with_uses_up_a_maximum_in_order() -> Result<()> {
    let conditions = vec![
        fixed("W-1", "80", Invoicing::Annually),
        fixed("W-2", "60", Invoicing::Quarterly),
        fixed("W-3", "60", Invoicing::Quarterly),
    ];
    let calculation = calculation(conditions);
    let found = calculation.with(&maximum(&["W-1", "W-2"], "EUR", "100"));
    let zero = Decimal::ZERO;
    let quarter = number("15");
    assert_eq!(
        values(&found)?,
        [
            // The first quarters came first.
            (number("80"), [zero, zero, zero, number("55")]),
            (number("20"), [quarter, quarter, quarter, zero]),
            (number("60"), [quarter; 4]),
        ]
    );
    let capped: Vec<bool> = found.iter().map(|one| one.capped).collect();
    assert_eq!(capped, [true, true, false]);
    let found = calculation.with(&maximum(&["W-3"], "USD", "100"));
    let last = values(&found)?.pop().context("W-3")?;
    assert_eq!(
        last,
        (number("50"), [quarter, quarter, quarter, number("5")])
    );
    let found = calculation.with(&maximum(&["W-1"], "EUR", "80"));
    assert!(found.iter().all(|one| !one.capped), "just enough");
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_with_never_exceeds_a_maximum(
        amounts in prop::collection::vec(0_i64..100_000, 1..5),
        limit in 0_i64..200_000,
    ) {
        let kinds = [Invoicing::Quarterly, Invoicing::BiAnnually, Invoicing::Annually];
        let conditions: Vec<Calculated> = amounts
            .iter()
            .zip(kinds.iter().cycle())
            .zip(1..)
            .map(|((amount, kind), id)| {
                fixed(&format!("W-{id}"), &Decimal::new(*amount, 2).to_string(), *kind)
            })
            .collect();
        let limit = Decimal::new(limit, 2);
        let agreed = Agreements {
            maximums: vec![Maximum {
                members: conditions.iter().map(Calculated::member).collect(),
                currency: "EUR".to_owned(),
                amount: limit,
            }],
            ..Agreements::default()
        };
        let found = values(&calculation(conditions).with(&agreed)).unwrap_or_default();
        prop_assert_eq!(found.len(), amounts.len());
        let expected = Decimal::new(amounts.iter().sum(), 2).min(limit);
        let year: Decimal = found.iter().map(|(value, _)| value).sum();
        let quarters: Decimal = found.iter().flat_map(|(_, quarters)| quarters).sum();
        prop_assert_eq!(year, expected);
        prop_assert_eq!(quarters, expected);
    }
}
