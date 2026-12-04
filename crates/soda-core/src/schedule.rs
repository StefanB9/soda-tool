//! Tier schedules: which rate a driver value earns, and what that pays.

use rust_decimal::Decimal;

use crate::{CoreError, Rate};

/// What an interpolated schedule pays below its first point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BelowFirst {
    /// Nothing: the first point is a hurdle.
    Hurdle,
    /// The first point's rate.
    Floor,
}

/// How a schedule turns a driver value into a rate and an amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TierRule {
    /// The rate of the highest threshold reached applies to the whole payout
    /// base.
    Retroactive,
    /// Each rate applies only to the slice of the base between its threshold
    /// and the next.
    Incremental,
    /// The rate runs linearly between points and applies to the whole payout
    /// base; it is capped at the last point's rate.
    Interpolated {
        /// What applies below the first point.
        below: BelowFirst,
    },
}

/// A rate that applies from a threshold of the driver on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TierPoint {
    threshold: Decimal,
    rate: Rate,
}

impl TierPoint {
    /// `rate` from `threshold` on, inclusive: "from 1M, 2%" applies at exactly
    /// 1M.
    pub fn new(threshold: Decimal, rate: Rate) -> Self {
        Self { threshold, rate }
    }

    /// The driver value where the point starts.
    pub fn threshold(&self) -> Decimal {
        self.threshold
    }

    /// The rate at the point.
    pub fn rate(&self) -> Rate {
        self.rate
    }
}

/// Tier points with strictly ascending thresholds, and the rule that reads
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    rule: TierRule,
    points: Vec<TierPoint>,
}

impl Schedule {
    /// A schedule; thresholds must strictly ascend, and interpolation needs two
    /// points.
    pub fn new(rule: TierRule, points: Vec<TierPoint>) -> Result<Self, CoreError> {
        if points.is_empty() {
            return Err(CoreError::EmptySchedule);
        }
        for pair in points.windows(2) {
            if let [previous, next] = pair
                && next.threshold <= previous.threshold
            {
                return Err(CoreError::UnorderedThresholds {
                    previous: previous.threshold,
                    next: next.threshold,
                });
            }
        }
        if matches!(rule, TierRule::Interpolated { .. }) && points.len() < 2 {
            return Err(CoreError::InterpolationNeedsTwoPoints);
        }
        Ok(Self { rule, points })
    }

    /// The rule.
    pub fn rule(&self) -> TierRule {
        self.rule
    }

    /// The points, by ascending threshold.
    pub fn points(&self) -> &[TierPoint] {
        &self.points
    }

    /// The rate `driver` earns. For incremental tiers this is the marginal
    /// rate: the rate of the slice the driver has reached.
    pub fn rate_at(&self, driver: Decimal) -> Result<Rate, CoreError> {
        let reached = self
            .points
            .partition_point(|point| point.threshold <= driver);
        match self.rule {
            TierRule::Retroactive | TierRule::Incremental => Ok(reached
                .checked_sub(1)
                .and_then(|index| self.points.get(index))
                .map_or(Rate::ZERO, TierPoint::rate)),
            TierRule::Interpolated { below } => {
                match (
                    reached.checked_sub(1).and_then(|i| self.points.get(i)),
                    self.points.get(reached),
                ) {
                    (Some(low), Some(high)) => interpolate(*low, *high, driver),
                    (Some(last), None) => Ok(last.rate),
                    (None, Some(first)) => Ok(match below {
                        BelowFirst::Hurdle => Rate::ZERO,
                        BelowFirst::Floor => first.rate,
                    }),
                    (None, None) => Ok(Rate::ZERO),
                }
            }
        }
    }

    /// What the schedule pays for `driver` on `payout_base`. Incremental tiers
    /// slice the payout base itself, so there the two must be equal.
    pub fn amount(&self, driver: Decimal, payout_base: Decimal) -> Result<Decimal, CoreError> {
        match self.rule {
            TierRule::Retroactive | TierRule::Interpolated { .. } => self
                .rate_at(driver)?
                .fraction()
                .checked_mul(payout_base)
                .ok_or(CoreError::Overflow),
            TierRule::Incremental if driver != payout_base => {
                Err(CoreError::IncrementalNeedsSameBase)
            }
            TierRule::Incremental => self.sliced(driver),
        }
    }

    /// Each tier's rate on the part of `base` between its threshold and the
    /// next one.
    fn sliced(&self, base: Decimal) -> Result<Decimal, CoreError> {
        let mut total = Decimal::ZERO;
        for (index, point) in self.points.iter().enumerate() {
            if base <= point.threshold {
                break;
            }
            let top = self
                .points
                .get(index + 1)
                .map_or(base, |next| next.threshold.min(base));
            total = top
                .checked_sub(point.threshold)
                .and_then(|slice| slice.checked_mul(point.rate.fraction()))
                .and_then(|pay| total.checked_add(pay))
                .ok_or(CoreError::Overflow)?;
        }
        Ok(total)
    }
}

/// The rate on the line from `low` to `high` at `driver`, which lies between
/// them.
fn interpolate(low: TierPoint, high: TierPoint, driver: Decimal) -> Result<Rate, CoreError> {
    // Multiplying before dividing keeps the quotient's rounding to a single
    // step.
    let fraction = high
        .rate
        .fraction()
        .checked_sub(low.rate.fraction())
        .and_then(|rise| rise.checked_mul(driver - low.threshold))
        .and_then(|scaled| scaled.checked_div(high.threshold - low.threshold))
        .and_then(|step| low.rate.fraction().checked_add(step))
        .ok_or(CoreError::Overflow)?;
    Rate::from_fraction(fraction)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;
    use crate::{CoreError, Rate, test_support::property};

    fn dec(text: &str) -> Result<Decimal> {
        Ok(text.parse()?)
    }

    fn point(threshold: &str, percent: &str) -> Result<TierPoint> {
        Ok(TierPoint::new(
            dec(threshold)?,
            Rate::from_percent(dec(percent)?)?,
        ))
    }

    /// From 1M: 1%, from 2M: 2%.
    fn two_tiers(rule: TierRule) -> Result<Schedule> {
        Ok(Schedule::new(
            rule,
            vec![point("1000000", "1")?, point("2000000", "2")?],
        )?)
    }

    fn rate_at(schedule: &Schedule, driver: &str) -> Result<Decimal> {
        Ok(schedule.rate_at(dec(driver)?)?.percent())
    }

    #[test]
    fn test_schedule_new_rejects_no_points() {
        assert_eq!(
            Schedule::new(TierRule::Retroactive, Vec::new()),
            Err(CoreError::EmptySchedule)
        );
    }

    #[test]
    fn test_schedule_new_rejects_thresholds_not_ascending() -> Result<()> {
        for second in ["1000000", "500000"] {
            let points = vec![point("1000000", "1")?, point(second, "2")?];
            match Schedule::new(TierRule::Retroactive, points) {
                Err(CoreError::UnorderedThresholds { previous, next }) => {
                    assert_eq!((previous, next), (dec("1000000")?, dec(second)?));
                }
                other => bail!("expected UnorderedThresholds, got {other:?}"),
            }
        }
        Ok(())
    }

    #[test]
    fn test_schedule_new_rejects_interpolation_with_one_point() -> Result<()> {
        let rule = TierRule::Interpolated {
            below: BelowFirst::Hurdle,
        };
        assert_eq!(
            Schedule::new(rule, vec![point("0", "1")?]),
            Err(CoreError::InterpolationNeedsTwoPoints)
        );
        Ok(())
    }

    #[test]
    fn test_schedule_retroactive_rate_steps_at_thresholds() -> Result<()> {
        let schedule = two_tiers(TierRule::Retroactive)?;
        assert_eq!(rate_at(&schedule, "999999.99")?, Decimal::ZERO);
        assert_eq!(rate_at(&schedule, "1000000")?, dec("1")?);
        assert_eq!(rate_at(&schedule, "1999999")?, dec("1")?);
        assert_eq!(rate_at(&schedule, "2000000")?, dec("2")?);
        assert_eq!(rate_at(&schedule, "9000000")?, dec("2")?);
        Ok(())
    }

    #[test]
    fn test_schedule_retroactive_amount_pays_rate_on_whole_payout_base() -> Result<()> {
        let schedule = two_tiers(TierRule::Retroactive)?;
        assert_eq!(
            schedule.amount(dec("2000000")?, dec("2000000")?)?,
            dec("40000")?
        );
        // Driver and payout base may differ: sales tonnes can drive a
        // purchase-value payout.
        assert_eq!(
            schedule.amount(dec("2500000")?, dec("3000000")?)?,
            dec("60000")?
        );
        Ok(())
    }

    #[test]
    fn test_schedule_incremental_amount_pays_each_slice_its_rate() -> Result<()> {
        let schedule = Schedule::new(
            TierRule::Incremental,
            vec![point("0", "1")?, point("1000000", "2")?],
        )?;
        let base = dec("1500000")?;
        assert_eq!(schedule.amount(base, base)?, dec("20000")?);
        Ok(())
    }

    #[test]
    fn test_schedule_incremental_pays_nothing_below_first_threshold() -> Result<()> {
        let schedule = two_tiers(TierRule::Incremental)?;
        let (below, above) = (dec("800000")?, dec("2500000")?);
        assert_eq!(schedule.amount(below, below)?, Decimal::ZERO);
        // 1% of 1M..2M plus 2% of 2M..2.5M.
        assert_eq!(schedule.amount(above, above)?, dec("20000")?);
        Ok(())
    }

    #[test]
    fn test_schedule_incremental_rate_is_the_marginal_rate() -> Result<()> {
        let schedule = two_tiers(TierRule::Incremental)?;
        assert_eq!(rate_at(&schedule, "1500000")?, dec("1")?);
        assert_eq!(rate_at(&schedule, "2500000")?, dec("2")?);
        Ok(())
    }

    #[test]
    fn test_schedule_incremental_rejects_a_different_payout_base() -> Result<()> {
        let schedule = two_tiers(TierRule::Incremental)?;
        assert_eq!(
            schedule.amount(dec("1500000")?, dec("1600000")?),
            Err(CoreError::IncrementalNeedsSameBase)
        );
        Ok(())
    }

    #[test]
    fn test_schedule_interpolated_rate_is_linear_between_points() -> Result<()> {
        let rule = TierRule::Interpolated {
            below: BelowFirst::Hurdle,
        };
        let schedule = Schedule::new(rule, vec![point("1000000", "1")?, point("2000000", "3")?])?;
        assert_eq!(rate_at(&schedule, "1500000")?, dec("2")?);
        assert_eq!(
            schedule.amount(dec("1500000")?, dec("1500000")?)?,
            dec("30000")?
        );
        Ok(())
    }

    #[test]
    fn test_schedule_interpolated_below_first_point_follows_declaration() -> Result<()> {
        let hurdle = two_tiers(TierRule::Interpolated {
            below: BelowFirst::Hurdle,
        })?;
        let floor = two_tiers(TierRule::Interpolated {
            below: BelowFirst::Floor,
        })?;
        assert_eq!(rate_at(&hurdle, "500000")?, Decimal::ZERO);
        assert_eq!(rate_at(&floor, "500000")?, dec("1")?);
        Ok(())
    }

    #[test]
    fn test_schedule_interpolated_caps_above_last_point() -> Result<()> {
        let schedule = two_tiers(TierRule::Interpolated {
            below: BelowFirst::Hurdle,
        })?;
        assert_eq!(rate_at(&schedule, "5000000")?, dec("2")?);
        Ok(())
    }

    #[test]
    fn test_schedule_accessors_return_rule_and_points() -> Result<()> {
        let schedule = two_tiers(TierRule::Retroactive)?;
        assert_eq!(schedule.rule(), TierRule::Retroactive);
        assert_eq!(schedule.points().len(), 2);
        assert_eq!(schedule.points()[1].threshold(), dec("2000000")?);
        assert_eq!(schedule.points()[1].rate().percent(), dec("2")?);
        Ok(())
    }

    /// One to five tier points: thresholds strictly ascending from up to 10M,
    /// rates non-decreasing in hundredths of a percent up to 25%.
    fn ascending_points() -> impl Strategy<Value = Vec<TierPoint>> {
        prop::collection::vec((1_i64..2_000_000, 0_i64..500), 1..=5).prop_filter_map(
            "valid points",
            |steps| {
                let mut threshold = 0_i64;
                let mut hundredths = 0_i64;
                steps
                    .into_iter()
                    .map(|(gap, rise)| {
                        threshold += gap;
                        hundredths += rise;
                        let rate = Rate::from_percent(Decimal::new(hundredths, 2)).ok()?;
                        Some(TierPoint::new(Decimal::from(threshold), rate))
                    })
                    .collect()
            },
        )
    }

    /// A driver from zero to 12M, in cents.
    fn driver() -> impl Strategy<Value = Decimal> {
        (0_i64..1_200_000_000).prop_map(|cents| Decimal::new(cents, 2))
    }

    fn max_rate(points: &[TierPoint]) -> Decimal {
        points
            .iter()
            .map(|point| point.rate().fraction())
            .max()
            .unwrap_or_default()
    }

    fn never_decreases(
        rule: TierRule,
        points: Vec<TierPoint>,
        a: Decimal,
        b: Decimal,
    ) -> Result<()> {
        let schedule = Schedule::new(rule, points)?;
        let (low, high) = (a.min(b), a.max(b));
        anyhow::ensure!(schedule.amount(low, low)? <= schedule.amount(high, high)?);
        Ok(())
    }

    fn incremental_is_continuous(points: Vec<TierPoint>, a: Decimal, b: Decimal) -> Result<()> {
        let bound = max_rate(&points) * (a - b).abs();
        let schedule = Schedule::new(TierRule::Incremental, points)?;
        let change = (schedule.amount(a, a)? - schedule.amount(b, b)?).abs();
        anyhow::ensure!(change <= bound, "jump of {change} exceeds {bound}");
        Ok(())
    }

    fn interpolation_meets_points(points: &[TierPoint], driver: Decimal) -> Result<()> {
        let rule = TierRule::Interpolated {
            below: BelowFirst::Floor,
        };
        let schedule = Schedule::new(rule, points.to_vec())?;
        for point in points {
            anyhow::ensure!(schedule.rate_at(point.threshold())? == point.rate());
        }
        let rate = schedule.rate_at(driver)?;
        let below = points.iter().rev().find(|p| p.threshold() <= driver);
        let above = points.iter().find(|p| p.threshold() >= driver);
        let low = below.or(above).map(TierPoint::rate);
        let high = above.or(below).map(TierPoint::rate);
        anyhow::ensure!(
            low.is_some_and(|low| low <= rate) && high.is_some_and(|high| rate <= high),
            "{rate} outside its neighbours {low:?}..{high:?}"
        );
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_schedule_retroactive_amount_never_decreases(
            points in ascending_points(), a in driver(), b in driver(),
        ) {
            property(never_decreases(TierRule::Retroactive, points, a, b))?;
        }

        #[test]
        fn test_schedule_incremental_amount_never_decreases(
            points in ascending_points(), a in driver(), b in driver(),
        ) {
            property(never_decreases(TierRule::Incremental, points, a, b))?;
        }

        #[test]
        fn test_schedule_incremental_amount_has_no_jumps(
            points in ascending_points(), a in driver(), b in driver(),
        ) {
            property(incremental_is_continuous(points, a, b))?;
        }

        #[test]
        fn test_schedule_interpolated_rate_meets_points_and_stays_between(
            points in ascending_points().prop_filter("two points", |p| p.len() >= 2),
            driver in driver(),
        ) {
            property(interpolation_meets_points(&points, driver))?;
        }
    }
}
