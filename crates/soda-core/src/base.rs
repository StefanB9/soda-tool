//! Pre-aggregated base figures: what a scope's lines add up to, bucket by
//! bucket.

use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::{CoreError, Currency, Money, Period, Tonnes};

/// What a base is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Measure {
    /// Net invoice value, in the series' currency.
    Value,
    /// Weight in tonnes.
    Tonnes,
}

/// The net value and weight of a scope's lines over some days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bucket {
    period: Period,
    value: Money,
    tonnes: Tonnes,
}

impl Bucket {
    /// The figures of the lines dated within `period`.
    pub fn new(period: Period, value: Money, tonnes: Tonnes) -> Self {
        Self {
            period,
            value,
            tonnes,
        }
    }

    /// The days covered.
    pub fn period(&self) -> Period {
        self.period
    }

    /// The net value.
    pub fn value(&self) -> Money {
        self.value
    }

    /// The weight.
    pub fn tonnes(&self) -> Tonnes {
        self.tonnes
    }

    fn measure(&self, measure: Measure) -> Decimal {
        match measure {
            Measure::Value => self.value.amount(),
            Measure::Tonnes => self.tonnes.value(),
        }
    }
}

/// Non-overlapping buckets in one currency, ordered by date. Gaps are allowed:
/// a month without lines simply has no bucket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseSeries {
    currency: Currency,
    buckets: Vec<Bucket>,
}

impl BaseSeries {
    /// Orders the buckets and checks they share the currency and no days.
    pub fn new(currency: Currency, mut buckets: Vec<Bucket>) -> Result<Self, CoreError> {
        if let Some(foreign) = buckets.iter().find(|b| b.value.currency() != currency) {
            return Err(CoreError::CurrencyMismatch {
                left: currency,
                right: foreign.value.currency(),
            });
        }
        buckets.sort_unstable_by_key(|bucket| bucket.period.start());
        for pair in buckets.windows(2) {
            if let [first, second] = pair
                && second.period.start() <= first.period.end()
            {
                return Err(CoreError::OverlappingBuckets {
                    first: first.period,
                    second: second.period,
                });
            }
        }
        Ok(Self { currency, buckets })
    }

    /// The currency of every value.
    pub fn currency(&self) -> Currency {
        self.currency
    }

    /// The buckets, earliest first.
    pub fn buckets(&self) -> &[Bucket] {
        &self.buckets
    }

    /// The last day any bucket covers: the base is known up to here.
    pub fn last_day(&self) -> Option<Date> {
        self.buckets.last().map(|bucket| bucket.period.end())
    }

    /// The sum of one measure over all buckets.
    pub fn total(&self, measure: Measure) -> Result<Decimal, CoreError> {
        self.buckets.iter().try_fold(Decimal::ZERO, |sum, bucket| {
            sum.checked_add(bucket.measure(measure))
                .ok_or(CoreError::Overflow)
        })
    }

    /// Only the buckets that end on or before `date`: the base as known then.
    #[must_use]
    pub fn through(&self, date: Date) -> Self {
        Self {
            currency: self.currency,
            buckets: self
                .buckets
                .iter()
                .filter(|bucket| bucket.period.end() <= date)
                .copied()
                .collect(),
        }
    }

    /// Checks every bucket lies inside `period`, so nothing outside a condition
    /// counts.
    pub fn ensure_within(&self, period: Period) -> Result<(), CoreError> {
        match self.buckets.iter().find(|bucket| {
            !(period.contains(bucket.period.start()) && period.contains(bucket.period.end()))
        }) {
            Some(bucket) => Err(CoreError::BucketOutsidePeriod {
                bucket: bucket.period,
                period,
            }),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use jiff::civil::Date;
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;
    use crate::{CoreError, Currency, Money, Period, Tonnes, test_support::property};

    fn eur() -> Result<Currency> {
        Ok(Currency::from_code("EUR")?)
    }

    fn month(year: i16, month: i8) -> Result<Period> {
        let start = Date::new(year, month, 1)?;
        Ok(Period::new(start, start.last_of_month())?)
    }

    fn bucket(period: Period, value: i64, tonnes: i64) -> Result<Bucket> {
        Ok(Bucket::new(
            period,
            Money::new(Decimal::from(value), eur()?),
            Tonnes::new(Decimal::from(tonnes)),
        ))
    }

    fn quarter() -> Result<BaseSeries> {
        Ok(BaseSeries::new(
            eur()?,
            vec![
                bucket(month(2026, 3)?, 300, 3)?,
                bucket(month(2026, 1)?, 100, 1)?,
                bucket(month(2026, 2)?, 200, 2)?,
            ],
        )?)
    }

    #[test]
    fn test_base_series_new_sorts_buckets_by_start() -> Result<()> {
        let starts: Vec<_> = quarter()?
            .buckets()
            .iter()
            .map(|b| b.period().start())
            .collect();
        assert_eq!(
            starts,
            vec![
                Date::new(2026, 1, 1)?,
                Date::new(2026, 2, 1)?,
                Date::new(2026, 3, 1)?
            ]
        );
        Ok(())
    }

    #[test]
    fn test_base_series_total_sums_each_measure() -> Result<()> {
        let series = quarter()?;
        assert_eq!(series.total(Measure::Value)?, Decimal::from(600));
        assert_eq!(series.total(Measure::Tonnes)?, Decimal::from(6));
        Ok(())
    }

    #[test]
    fn test_base_series_empty_totals_zero() -> Result<()> {
        let series = BaseSeries::new(eur()?, Vec::new())?;
        assert_eq!(series.total(Measure::Value)?, Decimal::ZERO);
        assert_eq!(series.last_day(), None);
        Ok(())
    }

    #[test]
    fn test_base_series_new_rejects_overlapping_buckets() -> Result<()> {
        let january = month(2026, 1)?;
        let mid = Period::new(Date::new(2026, 1, 15)?, Date::new(2026, 2, 14)?)?;
        match BaseSeries::new(eur()?, vec![bucket(mid, 1, 0)?, bucket(january, 1, 0)?]) {
            Err(CoreError::OverlappingBuckets { first, second }) => {
                assert_eq!((first, second), (january, mid));
            }
            other => bail!("expected OverlappingBuckets, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_base_series_new_rejects_foreign_currency() -> Result<()> {
        let usd = Bucket::new(
            month(2026, 1)?,
            Money::new(Decimal::ONE, Currency::from_code("USD")?),
            Tonnes::ZERO,
        );
        let result = BaseSeries::new(eur()?, vec![usd]);
        assert!(matches!(result, Err(CoreError::CurrencyMismatch { .. })));
        Ok(())
    }

    #[test]
    fn test_base_series_through_keeps_buckets_ending_by_date() -> Result<()> {
        let series = quarter()?.through(Date::new(2026, 2, 28)?);
        assert_eq!(series.total(Measure::Value)?, Decimal::from(300));
        assert_eq!(series.last_day(), Some(Date::new(2026, 2, 28)?));
        Ok(())
    }

    #[test]
    fn test_base_series_ensure_within_rejects_bucket_outside_period() -> Result<()> {
        let first_two = Period::new(Date::new(2026, 1, 1)?, Date::new(2026, 2, 28)?)?;
        match quarter()?.ensure_within(first_two) {
            Err(CoreError::BucketOutsidePeriod { bucket, period }) => {
                assert_eq!((bucket, period), (month(2026, 3)?, first_two));
            }
            other => bail!("expected BucketOutsidePeriod, got {other:?}"),
        }
        let year = Period::new(Date::new(2026, 1, 1)?, Date::new(2026, 12, 31)?)?;
        quarter()?.ensure_within(year)?;
        Ok(())
    }

    fn any_months() -> impl Strategy<Value = Vec<(i8, i64)>> {
        prop::collection::btree_map(1_i8..=12, -1_000_000_i64..1_000_000, 0..12)
            .prop_map(|months| months.into_iter().collect())
    }

    fn monthly_buckets(months: &[(i8, i64)]) -> Result<Vec<Bucket>> {
        months
            .iter()
            .map(|&(m, value)| bucket(month(2026, m)?, value, value))
            .collect()
    }

    fn through_splits_total(months: &[(i8, i64)], cut: i8) -> Result<()> {
        let series = BaseSeries::new(eur()?, monthly_buckets(months)?)?;
        let before = series
            .through(month(2026, cut)?.end())
            .total(Measure::Value)?;
        let after: i64 = months
            .iter()
            .filter(|(m, _)| *m > cut)
            .map(|(_, v)| v)
            .sum();
        anyhow::ensure!(before + Decimal::from(after) == series.total(Measure::Value)?);
        Ok(())
    }

    fn order_is_ignored(months: &[(i8, i64)]) -> Result<()> {
        let buckets = monthly_buckets(months)?;
        let mut reversed = buckets.clone();
        reversed.reverse();
        anyhow::ensure!(BaseSeries::new(eur()?, buckets)? == BaseSeries::new(eur()?, reversed)?);
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_base_series_through_splits_total(months in any_months(), cut in 1_i8..=12) {
            property(through_splits_total(&months, cut))?;
        }

        #[test]
        fn test_base_series_new_ignores_input_order(months in any_months()) {
            property(order_is_ignored(&months))?;
        }
    }
}
