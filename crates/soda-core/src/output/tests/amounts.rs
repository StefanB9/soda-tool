use anyhow::{Context, Result};
use proptest::prelude::*;
use rust_decimal::Decimal;

use super::{
    super::{
        period::Period,
        shares::{Share, amounts, tidy},
    },
    quarter,
};
use crate::Invoicing;

fn share(account: &str, percent: i64) -> Share {
    Share {
        account: account.to_owned(),
        share: Decimal::new(percent, 2),
    }
}

#[test]
fn test_period_follows_the_invoicing() -> Result<()> {
    for (invoicing, number, expected) in [
        (Invoicing::Quarterly, 1, "0101202631032026"),
        (Invoicing::Quarterly, 4, "0110202631122026"),
        (Invoicing::BiAnnually, 2, "0101202630062026"),
        (Invoicing::BiAnnually, 4, "0107202631122026"),
        (Invoicing::Annually, 4, "0101202631122026"),
    ] {
        let period = Period::of(invoicing, quarter(number)?).context("a period")?;
        assert_eq!(period.to_string(), expected);
        assert_eq!(Period::parse(expected), Some(period));
    }
    assert_eq!(Period::of(Invoicing::OneOff(Some(2)), quarter(2)?), None);
    Ok(())
}

#[test]
fn test_period_refuses_what_is_not_two_days() {
    for text in [
        "",
        "01012026",
        "3202202628022026",
        "3112202601012026",
        "x101202631032026",
    ] {
        assert_eq!(Period::parse(text), None, "{text}");
    }
}

#[test]
fn test_tidy_adds_negative_shares_to_the_largest() {
    let split = tidy(&[
        share("1", 30),
        share("2", 75),
        share("3", -5),
        share("4", 0),
    ]);
    assert_eq!(split.moved, Decimal::new(-5, 2));
    assert_eq!(split.shares, [share("1", 30), share("2", 70)]);
    assert_eq!(split.total, Decimal::ONE);
    assert!(split.is_complete());
    let part = tidy(&[share("1", 30), share("2", 60)]);
    assert!(!part.is_complete());
    assert_eq!(part.total, Decimal::new(90, 2));
    assert!(!tidy(&[]).is_complete());
}

#[test]
fn test_amounts_leave_the_rest_with_the_largest_share() {
    let third = Decimal::ONE / Decimal::from(3);
    let split = tidy(&["1", "2", "3"].map(|account| Share {
        account: account.to_owned(),
        share: third,
    }));
    let shares: Vec<_> = split.shares.iter().map(|share| share.share).collect();
    assert_eq!(
        shares,
        [
            Decimal::new(333_334, 6),
            Decimal::new(333_333, 6),
            Decimal::new(333_333, 6)
        ]
    );
    assert_eq!(
        amounts(&split.shares, Decimal::new(10, 2)),
        [4, 3, 3].map(|cents| Decimal::new(cents, 2))
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_amounts_always_add_up(
        weights in proptest::collection::vec(1_i64..1_000_000, 1..30),
        cents in 1_i64..100_000_000_000,
    ) {
        let sum: i64 = weights.iter().sum();
        let shares: Vec<_> = weights
            .iter()
            .enumerate()
            .map(|(index, weight)| Share {
                account: index.to_string(),
                share: Decimal::from(*weight) / Decimal::from(sum),
            })
            .collect();
        let split = tidy(&shares);
        prop_assert!(split.is_complete());
        prop_assert_eq!(split.shares.iter().map(|share| share.share).sum::<Decimal>(), Decimal::ONE);
        let amount = Decimal::new(cents, 2);
        prop_assert_eq!(amounts(&split.shares, amount).iter().sum::<Decimal>(), amount);
    }
}
