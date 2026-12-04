//! Estimating a condition's full-period outcome before the period has ended.

use jiff::{ToSpan, civil::Date};
use rust_decimal::Decimal;

use crate::{
    BaseSeries, Condition, CoreError, Figures, Measure, Money, Outcome, Period, condition::Totals,
};

/// How the period-end base is projected from the figures known so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstimateMethod {
    /// Linear: the year-to-date totals scaled by the period's days over the
    /// elapsed days.
    RunRate,
    /// Seasonal: the year-to-date totals scaled by how last year's full total
    /// relates to last year's total up to the same date. Uses the reference
    /// figures.
    PriorYearProfile,
    /// Totals a person or a planning export expects for the period's end.
    Manual {
        /// The driver base's expected total.
        driver: Decimal,
        /// The payout base's expected total.
        payout: Decimal,
    },
}

/// A projected full-period outcome, and how and when it was projected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Estimate {
    method: EstimateMethod,
    as_of: Date,
    projected: Outcome,
}

impl Estimate {
    /// The method used.
    pub fn method(&self) -> &EstimateMethod {
        &self.method
    }

    /// The date whose knowledge it reflects.
    pub fn as_of(&self) -> Date {
        self.as_of
    }

    /// The outcome projected for the whole period.
    pub fn projected(&self) -> Outcome {
        self.projected
    }
}

impl Condition {
    /// Projects the full-period outcome from the figures known on `as_of`.
    /// Figures dated later are ignored; growth still compares against the whole
    /// reference period.
    pub fn estimate(
        &self,
        figures: &Figures,
        as_of: Date,
        method: &EstimateMethod,
    ) -> Result<Estimate, CoreError> {
        let period = self.period();
        if as_of < period.start() {
            return Err(CoreError::EstimateBeforePeriod {
                as_of,
                start: period.start(),
            });
        }
        let known = self.totals(&figures.through(as_of))?;
        let projected = match (method, self.driver_measure()) {
            (_, None) => known,
            (EstimateMethod::RunRate, Some(_)) => {
                let elapsed = Period::new(period.start(), as_of.min(period.end()))?.days()?;
                let total = period.days()?;
                Totals {
                    driver: scale(known.driver, total.into(), elapsed.into())?,
                    payout: scale(known.payout, total.into(), elapsed.into())?,
                    ..known
                }
            }
            (EstimateMethod::PriorYearProfile, Some(measure)) => {
                let last_year = as_of
                    .checked_sub(1.year())
                    .map_err(|_| CoreError::DateOutOfRange)?;
                let driver = figures.driver_reference();
                let payout = figures.payout_reference();
                Totals {
                    driver: profile(known.driver, driver, measure, last_year, "driver")?,
                    payout: profile(known.payout, payout, Measure::Value, last_year, "payout")?,
                    ..known
                }
            }
            (EstimateMethod::Manual { driver, payout }, Some(_)) => Totals {
                driver: *driver,
                payout: *payout,
                ..known
            },
        };
        Ok(Estimate {
            method: method.clone(),
            as_of,
            projected: self.evaluate(&projected)?,
        })
    }
}

/// What a fixed `amount` over `period` has earned by the end of `through`, pro
/// rata by days. Cumulative, so monthly slices taken as differences add up to
/// the amount exactly.
pub fn pro_rata(amount: Money, period: Period, through: Date) -> Result<Money, CoreError> {
    if through < period.start() {
        return Ok(Money::zero(amount.currency()));
    }
    if through >= period.end() {
        return Ok(amount);
    }
    let elapsed = Period::new(period.start(), through)?.days()?;
    let share = scale(amount.amount(), elapsed.into(), period.days()?.into())?;
    Ok(Money::new(share, amount.currency()))
}

/// `value` times `numerator` over `denominator`, multiplying first so the
/// quotient rounds once.
fn scale(value: Decimal, numerator: Decimal, denominator: Decimal) -> Result<Decimal, CoreError> {
    value
        .checked_mul(numerator)
        .and_then(|product| product.checked_div(denominator))
        .ok_or(CoreError::Overflow)
}

/// `known` scaled by last year's full total over last year's total up to
/// `last_year`.
fn profile(
    known: Decimal,
    reference: Option<&BaseSeries>,
    measure: Measure,
    last_year: Date,
    base: &'static str,
) -> Result<Decimal, CoreError> {
    let reference = reference.ok_or(CoreError::MissingReference { base })?;
    let reference_known = reference.through(last_year).total(measure)?;
    if reference_known.is_zero() {
        return Err(CoreError::ProfileUnusable);
    }
    scale(known, reference.total(measure)?, reference_known)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use jiff::civil::Date;
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;
    use crate::{
        BaseKind, BaseSeries, BaseSpec, Condition, ConditionId, ConditionKind, CoreError, Driver,
        Figures, GrowthForm, Measure, Money, Period, Rate, Schedule, TierPoint, TierRule,
        test_support::{dec, eur, euros, monthly, property, scope, supplier, year},
    };

    fn purchases() -> Result<BaseSpec> {
        Ok(BaseSpec::new(scope(BaseKind::Purchases)?, Measure::Value))
    }

    /// 1% of the payout base, retroactively: the amount mirrors the projected
    /// base.
    fn one_percent() -> Result<Schedule> {
        let rate = Rate::from_percent(Decimal::ONE)?;
        Ok(Schedule::new(
            TierRule::Retroactive,
            vec![TierPoint::new(Decimal::ZERO, rate)],
        )?)
    }

    fn condition(period: Period, driver: Driver) -> Result<Condition> {
        let kind = ConditionKind::Rated {
            driver,
            payout: purchases()?,
            schedule: one_percent()?,
        };
        let id = ConditionId::new("4711-BONUS")?;
        Ok(Condition::new(id, supplier()?, period, eur()?, kind)?)
    }

    fn volume_2026() -> Result<Condition> {
        condition(year(2026)?, Driver::Volume(purchases()?))
    }

    fn date(y: i16, m: i8, d: i8) -> Result<Date> {
        Ok(Date::new(y, m, d)?)
    }

    fn same(series: BaseSeries) -> Figures {
        Figures::new(series.clone(), series)
    }

    #[test]
    fn test_estimate_run_rate_scales_by_elapsed_days() -> Result<()> {
        // 100 days from 1 January to 10 April; 31 of them elapsed by 31
        // January.
        let period = Period::new(date(2026, 1, 1)?, date(2026, 4, 10)?)?;
        let condition = condition(period, Driver::Volume(purchases()?))?;
        let figures = same(monthly(2026, &[(1, 310, 0)])?);
        let estimate =
            condition.estimate(&figures, date(2026, 1, 31)?, &EstimateMethod::RunRate)?;
        assert_eq!(estimate.projected().payout_base(), euros("1000")?);
        assert_eq!(estimate.projected().amount(), euros("10")?);
        assert_eq!(estimate.method(), &EstimateMethod::RunRate);
        assert_eq!(estimate.as_of(), date(2026, 1, 31)?);
        Ok(())
    }

    #[test]
    fn test_estimate_ignores_figures_after_the_estimate_date() -> Result<()> {
        let figures = same(monthly(2026, &[(1, 310, 0), (2, 1_000_000, 0)])?);
        let as_of = date(2026, 1, 31)?;
        let estimate = volume_2026()?.estimate(&figures, as_of, &EstimateMethod::RunRate)?;
        // 310 over 31 of 365 days.
        assert_eq!(estimate.projected().payout_base(), euros("3650")?);
        Ok(())
    }

    #[test]
    fn test_estimate_run_rate_after_period_end_is_the_actuals() -> Result<()> {
        let figures = same(monthly(2026, &[(1, 500, 0), (12, 700, 0)])?);
        let as_of = date(2027, 2, 15)?;
        let estimate = volume_2026()?.estimate(&figures, as_of, &EstimateMethod::RunRate)?;
        assert_eq!(estimate.projected().payout_base(), euros("1200")?);
        Ok(())
    }

    #[test]
    fn test_estimate_before_period_start_is_an_error() -> Result<()> {
        let figures = same(BaseSeries::new(eur()?, Vec::new())?);
        let as_of = date(2025, 12, 31)?;
        match volume_2026()?.estimate(&figures, as_of, &EstimateMethod::RunRate) {
            Err(CoreError::EstimateBeforePeriod {
                as_of: reported,
                start,
            }) => {
                assert_eq!((reported, start), (as_of, date(2026, 1, 1)?));
            }
            other => bail!("expected EstimateBeforePeriod, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_estimate_prior_year_profile_follows_last_years_shape() -> Result<()> {
        // Last year January was a tenth of the year: this January's 200
        // projects to 2000.
        let prior = monthly(2025, &[(1, 100, 0), (6, 400, 0), (11, 500, 0)])?;
        let figures = same(monthly(2026, &[(1, 200, 0)])?)
            .with_driver_reference(prior.clone())
            .with_payout_reference(prior);
        let as_of = date(2026, 1, 31)?;
        let estimate =
            volume_2026()?.estimate(&figures, as_of, &EstimateMethod::PriorYearProfile)?;
        assert_eq!(estimate.projected().payout_base(), euros("2000")?);
        Ok(())
    }

    #[test]
    fn test_estimate_prior_year_profile_mid_month_reads_last_year_to_the_same_day() -> Result<()> {
        // On 15 February only January is known, this year and last: February
        // 2025 must not count towards last year's known share.
        let prior = monthly(2025, &[(1, 100, 0), (2, 100, 0), (11, 800, 0)])?;
        let figures = same(monthly(2026, &[(1, 200, 0)])?)
            .with_driver_reference(prior.clone())
            .with_payout_reference(prior);
        let as_of = date(2026, 2, 15)?;
        let estimate =
            volume_2026()?.estimate(&figures, as_of, &EstimateMethod::PriorYearProfile)?;
        assert_eq!(estimate.projected().payout_base(), euros("2000")?);
        Ok(())
    }

    #[test]
    fn test_estimate_prior_year_profile_needs_reference_figures() -> Result<()> {
        let figures = same(monthly(2026, &[(1, 200, 0)])?);
        let as_of = date(2026, 1, 31)?;
        assert_eq!(
            volume_2026()?.estimate(&figures, as_of, &EstimateMethod::PriorYearProfile),
            Err(CoreError::MissingReference { base: "driver" })
        );
        Ok(())
    }

    #[test]
    fn test_estimate_prior_year_profile_needs_figures_up_to_the_date() -> Result<()> {
        let prior = monthly(2025, &[(6, 400, 0)])?;
        let figures = same(monthly(2026, &[(1, 200, 0)])?)
            .with_driver_reference(prior.clone())
            .with_payout_reference(prior);
        let as_of = date(2026, 1, 31)?;
        assert_eq!(
            volume_2026()?.estimate(&figures, as_of, &EstimateMethod::PriorYearProfile),
            Err(CoreError::ProfileUnusable)
        );
        Ok(())
    }

    #[test]
    fn test_estimate_manual_takes_the_given_totals() -> Result<()> {
        let figures = same(monthly(2026, &[(1, 200, 0)])?);
        let method = EstimateMethod::Manual {
            driver: dec("1500000")?,
            payout: dec("1400000")?,
        };
        let estimate = volume_2026()?.estimate(&figures, date(2026, 1, 31)?, &method)?;
        assert_eq!(estimate.projected().driver(), dec("1500000")?);
        assert_eq!(estimate.projected().amount(), euros("14000")?);
        Ok(())
    }

    #[test]
    fn test_estimate_growth_compares_projection_with_full_reference() -> Result<()> {
        let tiers = Schedule::new(
            TierRule::Retroactive,
            vec![
                TierPoint::new(Decimal::ZERO, Rate::ZERO),
                TierPoint::new(Decimal::from(10), Rate::from_percent(Decimal::from(2))?),
            ],
        )?;
        let growth = Driver::Growth {
            base: purchases()?,
            form: GrowthForm::WholeBase,
            entered_reference: Some(dec("1000")?),
        };
        let kind = ConditionKind::Rated {
            driver: growth,
            payout: purchases()?,
            schedule: tiers,
        };
        let id = ConditionId::new("4711-GROWTH")?;
        let condition = Condition::new(id, supplier()?, year(2026)?, eur()?, kind)?;
        // 310 in 31 days runs at 3650 a year: 265% over last year's full 1000.
        let figures = same(monthly(2026, &[(1, 310, 0)])?);
        let estimate =
            condition.estimate(&figures, date(2026, 1, 31)?, &EstimateMethod::RunRate)?;
        assert_eq!(estimate.projected().driver(), dec("265")?);
        assert_eq!(estimate.projected().amount(), euros("73")?);
        Ok(())
    }

    #[test]
    fn test_estimate_fixed_is_the_agreed_amount() -> Result<()> {
        let kind = ConditionKind::Fixed {
            amount: euros("12000")?,
        };
        let id = ConditionId::new("4711-WKZ")?;
        let condition = Condition::new(id, supplier()?, year(2026)?, eur()?, kind)?;
        let figures = same(BaseSeries::new(eur()?, Vec::new())?);
        let estimate =
            condition.estimate(&figures, date(2026, 3, 31)?, &EstimateMethod::RunRate)?;
        assert_eq!(estimate.projected().amount(), euros("12000")?);
        Ok(())
    }

    #[test]
    fn test_pro_rata_earns_by_elapsed_days() -> Result<()> {
        let period = Period::new(date(2026, 1, 1)?, date(2026, 4, 10)?)?;
        let amount = euros("1000")?;
        assert_eq!(pro_rata(amount, period, date(2026, 1, 31)?)?, euros("310")?);
        assert_eq!(pro_rata(amount, period, date(2025, 12, 31)?)?, euros("0")?);
        assert_eq!(pro_rata(amount, period, date(2026, 6, 30)?)?, amount);
        Ok(())
    }

    fn profile_scales_exactly(prior: &[(i8, i64, i64)], factor: i64, cut: i8) -> Result<()> {
        let current: Vec<_> = prior.iter().map(|&(m, v, t)| (m, v * factor, t)).collect();
        let prior = monthly(2025, prior)?;
        let known = prior
            .through(date(2025, cut, 1)?.last_of_month())
            .total(Measure::Value)?;
        let figures = same(monthly(2026, &current)?)
            .with_driver_reference(prior.clone())
            .with_payout_reference(prior.clone());
        let as_of = date(2026, cut, 1)?.last_of_month();
        let result = volume_2026()?.estimate(&figures, as_of, &EstimateMethod::PriorYearProfile);
        if known.is_zero() {
            anyhow::ensure!(result == Err(CoreError::ProfileUnusable));
        } else {
            let expected = prior.total(Measure::Value)? * Decimal::from(factor);
            anyhow::ensure!(result?.projected().payout_base().amount() == expected);
        }
        Ok(())
    }

    fn run_rate_at_end_is_actuals(months: &[(i8, i64, i64)]) -> Result<()> {
        let series = monthly(2026, months)?;
        let estimate = volume_2026()?.estimate(
            &same(series.clone()),
            date(2026, 12, 31)?,
            &EstimateMethod::RunRate,
        )?;
        anyhow::ensure!(
            estimate.projected().payout_base().amount() == series.total(Measure::Value)?
        );
        Ok(())
    }

    fn pro_rata_months_sum_to_amount(cents: i64, length: i64) -> Result<()> {
        let start = date(2026, 1, 1)?;
        let period = Period::new(start, start.checked_add(jiff::Span::new().days(length))?)?;
        let amount = Money::new(Decimal::new(cents, 2), eur()?);
        let mut previous = Money::zero(eur()?);
        let mut sum = Money::zero(eur()?);
        for month in period.months()? {
            let earned = pro_rata(amount, period, month.end())?;
            sum = sum.checked_add(earned.checked_sub(previous)?)?;
            previous = earned;
        }
        anyhow::ensure!(sum == amount, "{sum} != {amount}");
        Ok(())
    }

    fn any_months() -> impl Strategy<Value = Vec<(i8, i64, i64)>> {
        prop::collection::btree_map(1_i8..=12, 1_i64..1_000_000, 1..12)
            .prop_map(|months| months.into_iter().map(|(m, v)| (m, v, 0)).collect())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_estimate_prior_year_profile_projects_a_scaled_year_exactly(
            prior in any_months(), factor in 1_i64..5, cut in 1_i8..=12,
        ) {
            property(profile_scales_exactly(&prior, factor, cut))?;
        }

        #[test]
        fn test_estimate_run_rate_equals_actuals_once_the_period_is_complete(
            months in any_months(),
        ) {
            property(run_rate_at_end_is_actuals(&months))?;
        }

        #[test]
        fn test_pro_rata_monthly_slices_sum_to_the_amount(
            cents in -10_000_000_i64..10_000_000, length in 0_i64..800,
        ) {
            property(pro_rata_months_sum_to_amount(cents, length))?;
        }
    }
}
