//! Calculating a condition from the base figures of its period.

use jiff::civil::Date;
use rust_decimal::Decimal;

use super::{Condition, ConditionKind, Driver, GrowthForm};
use crate::{BaseSeries, CoreError, GrowthPct, Measure, Money, Rate};

/// The base figures a condition is calculated from, each pre-aggregated for its
/// scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Figures {
    driver: BaseSeries,
    payout: BaseSeries,
    driver_reference: Option<BaseSeries>,
    payout_reference: Option<BaseSeries>,
}

impl Figures {
    /// The driver's and the payout base's figures in the condition period. When
    /// both bases are the same, pass the same series twice.
    pub fn new(driver: BaseSeries, payout: BaseSeries) -> Self {
        Self {
            driver,
            payout,
            driver_reference: None,
            payout_reference: None,
        }
    }

    /// Adds the driver's figures for the same range a year earlier, for growth.
    #[must_use]
    pub fn with_driver_reference(mut self, series: BaseSeries) -> Self {
        self.driver_reference = Some(series);
        self
    }

    /// Adds the payout base's figures for the same range a year earlier, for
    /// increase-only growth.
    #[must_use]
    pub fn with_payout_reference(mut self, series: BaseSeries) -> Self {
        self.payout_reference = Some(series);
        self
    }

    /// The figures as known on `date`: the period's buckets that end by then,
    /// with the references whole, since last year is complete.
    pub(crate) fn through(&self, date: Date) -> Self {
        Self {
            driver: self.driver.through(date),
            payout: self.payout.through(date),
            driver_reference: self.driver_reference.clone(),
            payout_reference: self.payout_reference.clone(),
        }
    }

    /// The driver's reference figures, if given.
    pub(crate) fn driver_reference(&self) -> Option<&BaseSeries> {
        self.driver_reference.as_ref()
    }

    /// The payout base's reference figures, if given.
    pub(crate) fn payout_reference(&self) -> Option<&BaseSeries> {
        self.payout_reference.as_ref()
    }

    fn all(&self) -> impl Iterator<Item = &BaseSeries> {
        [Some(&self.driver), Some(&self.payout)]
            .into_iter()
            .chain([
                self.driver_reference.as_ref(),
                self.payout_reference.as_ref(),
            ])
            .flatten()
    }
}

/// What a condition comes to, with the figures that produced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    driver: Decimal,
    rate: Rate,
    payout_base: Money,
    amount: Money,
}

impl Outcome {
    /// The driver value that picked the rate: a total, or growth in percent.
    /// Zero for fixed amounts.
    pub fn driver(&self) -> Decimal {
        self.driver
    }

    /// The rate earned. Zero for fixed amounts.
    pub fn rate(&self) -> Rate {
        self.rate
    }

    /// What the rate was paid on. Zero for fixed amounts.
    pub fn payout_base(&self) -> Money {
        self.payout_base
    }

    /// The amount, at full precision.
    pub fn amount(&self) -> Money {
        self.amount
    }
}

/// The base totals a condition is evaluated on: actuals, or projections of
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Totals {
    pub(crate) driver: Decimal,
    pub(crate) payout: Decimal,
    pub(crate) driver_reference: Option<Decimal>,
    pub(crate) payout_reference: Option<Decimal>,
}

impl Condition {
    /// The amount the figures earn. Fixed amounts ignore the figures.
    pub fn calculate(&self, figures: &Figures) -> Result<Outcome, CoreError> {
        self.evaluate(&self.totals(figures)?)
    }

    /// The figures' totals, after checking their currency and that each lies in
    /// its period. Fixed amounts have none.
    pub(crate) fn totals(&self, figures: &Figures) -> Result<Totals, CoreError> {
        let ConditionKind::Rated { driver, .. } = &self.kind else {
            return Ok(Totals::default());
        };
        if let Some(foreign) = figures.all().find(|s| s.currency() != self.currency) {
            return Err(CoreError::CurrencyMismatch {
                left: self.currency,
                right: foreign.currency(),
            });
        }
        figures.driver.ensure_within(self.period)?;
        figures.payout.ensure_within(self.period)?;
        let reference_period = self.period.same_range_last_year()?;
        for reference in [&figures.driver_reference, &figures.payout_reference]
            .into_iter()
            .flatten()
        {
            reference.ensure_within(reference_period)?;
        }
        let measure = driver.base().measure();
        let total = |series: &Option<BaseSeries>, measure| {
            series.as_ref().map(|s| s.total(measure)).transpose()
        };
        Ok(Totals {
            driver: figures.driver.total(measure)?,
            payout: figures.payout.total(Measure::Value)?,
            driver_reference: total(&figures.driver_reference, measure)?,
            payout_reference: total(&figures.payout_reference, Measure::Value)?,
        })
    }

    /// What the driver measures; fixed amounts have no driver.
    pub(crate) fn driver_measure(&self) -> Option<Measure> {
        match &self.kind {
            ConditionKind::Rated { driver, .. } => Some(driver.base().measure()),
            ConditionKind::Fixed { .. } => None,
        }
    }

    /// The amount the totals earn. Entered references take precedence over the
    /// totals'.
    pub(crate) fn evaluate(&self, totals: &Totals) -> Result<Outcome, CoreError> {
        let (driver, schedule) = match &self.kind {
            ConditionKind::Fixed { amount } => {
                return Ok(Outcome {
                    driver: Decimal::ZERO,
                    rate: Rate::ZERO,
                    payout_base: Money::zero(self.currency),
                    amount: *amount,
                });
            }
            ConditionKind::Rated {
                driver, schedule, ..
            } => (driver, schedule),
        };
        let (value, payout) = match driver {
            Driver::Volume(_) => (totals.driver, totals.payout),
            Driver::Growth {
                form,
                entered_reference,
                ..
            } => {
                let reference = entered_reference
                    .or(totals.driver_reference)
                    .ok_or(CoreError::MissingReference { base: "driver" })?;
                let growth = GrowthPct::between(totals.driver, reference)?.percent();
                (growth, payout_for(form, totals)?)
            }
        };
        let rate = schedule.rate_at(value)?;
        let amount = schedule.amount(value, payout)?;
        Ok(Outcome {
            driver: value,
            rate,
            payout_base: Money::new(payout, self.currency),
            amount: Money::new(amount, self.currency),
        })
    }
}

/// What a growth condition's rate is paid on.
fn payout_for(form: &GrowthForm, totals: &Totals) -> Result<Decimal, CoreError> {
    match form {
        GrowthForm::WholeBase => Ok(totals.payout),
        GrowthForm::IncreaseOnly {
            entered_payout_reference,
        } => {
            let reference = entered_payout_reference
                .map(Money::amount)
                .or(totals.payout_reference)
                .ok_or(CoreError::MissingReference { base: "payout" })?;
            let increase = totals
                .payout
                .checked_sub(reference)
                .ok_or(CoreError::Overflow)?;
            Ok(increase.max(Decimal::ZERO))
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;
    use crate::{
        BaseKind, BaseSeries, Bucket, Condition, ConditionId, ConditionKind, CoreError, Currency,
        Driver, GrowthForm, Measure, Money, Rate, Schedule, TierPoint, TierRule, Tonnes,
        condition::BaseSpec,
        test_support::{dec, eur, euros, month, monthly, property, scope, supplier, year},
    };

    fn schedule(rule: TierRule, points: &[(i64, &str)]) -> Result<Schedule> {
        let points = points
            .iter()
            .map(|&(threshold, percent)| {
                Ok(TierPoint::new(
                    Decimal::from(threshold),
                    Rate::from_percent(dec(percent)?)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Schedule::new(rule, points)?)
    }

    fn purchases() -> Result<BaseSpec> {
        Ok(BaseSpec::new(scope(BaseKind::Purchases)?, Measure::Value))
    }

    fn rated(driver: Driver, schedule: Schedule) -> Result<Condition> {
        let kind = ConditionKind::Rated {
            driver,
            payout: purchases()?,
            schedule,
        };
        let id = ConditionId::new("4711-2026-BONUS")?;
        Ok(Condition::new(id, supplier()?, year(2026)?, eur()?, kind)?)
    }

    fn growth(form: GrowthForm, entered_reference: Option<Decimal>) -> Result<Driver> {
        Ok(Driver::Growth {
            base: purchases()?,
            form,
            entered_reference,
        })
    }

    /// One bucket in January of `in_year`.
    fn january(in_year: i16, value: i64) -> Result<BaseSeries> {
        monthly(in_year, &[(1, value, 0)])
    }

    #[test]
    fn test_calculate_flat_rate_pays_on_payout_base() -> Result<()> {
        let condition = rated(
            Driver::Volume(purchases()?),
            schedule(TierRule::Retroactive, &[(0, "2")])?,
        )?;
        let series = monthly(2026, &[(1, 400_000, 0), (2, 600_000, 0)])?;
        let outcome = condition.calculate(&Figures::new(series.clone(), series))?;
        assert_eq!(outcome.driver(), dec("1000000")?);
        assert_eq!(outcome.rate().percent(), dec("2")?);
        assert_eq!(outcome.payout_base(), euros("1000000")?);
        assert_eq!(outcome.amount(), euros("20000")?);
        Ok(())
    }

    #[test]
    fn test_calculate_driver_can_be_another_base_and_measure() -> Result<()> {
        // Sales tonnes pick the rate; purchase value is what it multiplies.
        let tonnes = BaseSpec::new(scope(BaseKind::Sales)?, Measure::Tonnes);
        let condition = rated(
            Driver::Volume(tonnes),
            schedule(TierRule::Retroactive, &[(0, "1"), (500, "2")])?,
        )?;
        let figures = Figures::new(monthly(2026, &[(3, 0, 600)])?, january(2026, 1_000_000)?);
        let outcome = condition.calculate(&figures)?;
        assert_eq!(outcome.driver(), dec("600")?);
        assert_eq!(outcome.amount(), euros("20000")?);
        Ok(())
    }

    #[test]
    fn test_calculate_growth_on_whole_base_uses_computed_reference() -> Result<()> {
        let condition = rated(
            growth(GrowthForm::WholeBase, None)?,
            schedule(TierRule::Retroactive, &[(0, "0"), (10, "2")])?,
        )?;
        let current = january(2026, 1_200_000)?;
        let figures =
            Figures::new(current.clone(), current).with_driver_reference(january(2025, 1_000_000)?);
        let outcome = condition.calculate(&figures)?;
        assert_eq!(outcome.driver(), dec("20")?);
        assert_eq!(outcome.amount(), euros("24000")?);
        Ok(())
    }

    #[test]
    fn test_calculate_growth_entered_reference_overrides_computed() -> Result<()> {
        let condition = rated(
            growth(GrowthForm::WholeBase, Some(dec("1100000")?))?,
            schedule(TierRule::Retroactive, &[(0, "0"), (10, "2")])?,
        )?;
        let current = january(2026, 1_200_000)?;
        let figures =
            Figures::new(current.clone(), current).with_driver_reference(january(2025, 1_000_000)?);
        // 1.2M over the entered 1.1M is 9.09%: below the 10% tier.
        assert!(condition.calculate(&figures)?.amount().is_zero());
        Ok(())
    }

    #[test]
    fn test_calculate_growth_increase_only_pays_on_payout_increase() -> Result<()> {
        let condition = rated(
            growth(
                GrowthForm::IncreaseOnly {
                    entered_payout_reference: None,
                },
                None,
            )?,
            schedule(TierRule::Retroactive, &[(0, "5")])?,
        )?;
        let (current, reference) = (january(2026, 1_200_000)?, january(2025, 1_000_000)?);
        let figures = Figures::new(current.clone(), current)
            .with_driver_reference(reference.clone())
            .with_payout_reference(reference);
        let outcome = condition.calculate(&figures)?;
        assert_eq!(outcome.payout_base(), euros("200000")?);
        assert_eq!(outcome.amount(), euros("10000")?);
        Ok(())
    }

    #[test]
    fn test_calculate_growth_increase_only_uses_entered_payout_reference() -> Result<()> {
        let condition = rated(
            growth(
                GrowthForm::IncreaseOnly {
                    entered_payout_reference: Some(euros("1100000")?),
                },
                Some(dec("1000000")?),
            )?,
            schedule(TierRule::Retroactive, &[(0, "5")])?,
        )?;
        let current = january(2026, 1_200_000)?;
        let outcome = condition.calculate(&Figures::new(current.clone(), current))?;
        assert_eq!(outcome.amount(), euros("5000")?);
        Ok(())
    }

    #[test]
    fn test_calculate_growth_increase_only_pays_nothing_on_a_decrease() -> Result<()> {
        let condition = rated(
            growth(
                GrowthForm::IncreaseOnly {
                    entered_payout_reference: Some(euros("1000000")?),
                },
                Some(dec("1000000")?),
            )?,
            schedule(TierRule::Retroactive, &[(-100, "5")])?,
        )?;
        let current = january(2026, 900_000)?;
        let outcome = condition.calculate(&Figures::new(current.clone(), current))?;
        assert!(outcome.payout_base().is_zero());
        assert!(outcome.amount().is_zero());
        Ok(())
    }

    #[test]
    fn test_calculate_growth_without_reference_is_an_error() -> Result<()> {
        let current = january(2026, 1_200_000)?;
        let whole = rated(
            growth(GrowthForm::WholeBase, None)?,
            schedule(TierRule::Retroactive, &[(0, "2")])?,
        )?;
        let figures = Figures::new(current.clone(), current.clone());
        assert_eq!(
            whole.calculate(&figures),
            Err(CoreError::MissingReference { base: "driver" })
        );
        let increase = rated(
            growth(
                GrowthForm::IncreaseOnly {
                    entered_payout_reference: None,
                },
                Some(dec("1000000")?),
            )?,
            schedule(TierRule::Retroactive, &[(0, "2")])?,
        )?;
        assert_eq!(
            increase.calculate(&figures),
            Err(CoreError::MissingReference { base: "payout" })
        );
        Ok(())
    }

    #[test]
    fn test_calculate_incremental_slices_the_payout_base() -> Result<()> {
        let condition = rated(
            Driver::Volume(purchases()?),
            schedule(TierRule::Incremental, &[(0, "1"), (1_000_000, "2")])?,
        )?;
        let series = january(2026, 1_500_000)?;
        let outcome = condition.calculate(&Figures::new(series.clone(), series))?;
        assert_eq!(outcome.amount(), euros("20000")?);
        Ok(())
    }

    #[test]
    fn test_calculate_fixed_pays_its_amount() -> Result<()> {
        let kind = ConditionKind::Fixed {
            amount: euros("12000")?,
        };
        let id = ConditionId::new("4711-2026-WKZ")?;
        let condition = Condition::new(id, supplier()?, year(2026)?, eur()?, kind)?;
        let empty = BaseSeries::new(eur()?, Vec::new())?;
        let outcome = condition.calculate(&Figures::new(empty.clone(), empty))?;
        assert_eq!(outcome.amount(), euros("12000")?);
        assert_eq!(outcome.rate(), Rate::ZERO);
        Ok(())
    }

    #[test]
    fn test_calculate_rejects_series_in_another_currency() -> Result<()> {
        let condition = rated(
            Driver::Volume(purchases()?),
            schedule(TierRule::Retroactive, &[(0, "2")])?,
        )?;
        let usd = Currency::from_code("USD")?;
        let dollars = BaseSeries::new(
            usd,
            vec![Bucket::new(
                month(2026, 1)?,
                Money::new(Decimal::ONE, usd),
                Tonnes::ZERO,
            )],
        )?;
        let result = condition.calculate(&Figures::new(dollars.clone(), dollars));
        assert!(matches!(result, Err(CoreError::CurrencyMismatch { .. })));
        Ok(())
    }

    #[test]
    fn test_calculate_rejects_buckets_outside_the_periods() -> Result<()> {
        let whole = rated(
            growth(GrowthForm::WholeBase, None)?,
            schedule(TierRule::Retroactive, &[(0, "2")])?,
        )?;
        let (current, stale) = (january(2026, 1)?, january(2024, 1)?);
        for figures in [
            Figures::new(stale.clone(), current.clone()),
            Figures::new(current.clone(), current.clone()).with_driver_reference(stale),
        ] {
            match whole.calculate(&figures) {
                Err(CoreError::BucketOutsidePeriod { .. }) => {}
                other => bail!("expected BucketOutsidePeriod, got {other:?}"),
            }
        }
        Ok(())
    }

    fn increase_never_exceeds_whole(current: i64, reference: i64, percent: i64) -> Result<()> {
        let tiers = schedule(TierRule::Retroactive, &[(-100, &percent.to_string())])?;
        let reference_value = Some(Decimal::from(reference));
        let whole = rated(
            growth(GrowthForm::WholeBase, reference_value)?,
            tiers.clone(),
        )?;
        let increase = rated(
            growth(
                GrowthForm::IncreaseOnly {
                    entered_payout_reference: Some(Money::new(Decimal::from(reference), eur()?)),
                },
                reference_value,
            )?,
            tiers,
        )?;
        let series = january(2026, current)?;
        let figures = Figures::new(series.clone(), series);
        let (whole, increase) = (whole.calculate(&figures)?, increase.calculate(&figures)?);
        anyhow::ensure!(increase.amount().amount() <= whole.amount().amount());
        anyhow::ensure!(
            whole.amount().amount() == whole.rate().fraction() * whole.payout_base().amount()
        );
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_calculate_increase_only_never_exceeds_whole_base(
            current in 0_i64..10_000_000,
            reference in 1_i64..10_000_000,
            percent in 0_i64..30,
        ) {
            property(increase_never_exceeds_whole(current, reference, percent))?;
        }
    }
}
