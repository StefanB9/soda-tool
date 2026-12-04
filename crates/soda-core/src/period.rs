//! Inclusive date ranges: condition periods, months and reference periods.

use std::fmt;

use jiff::{ToSpan, civil::Date};

use crate::CoreError;

/// An inclusive range of calendar days, never empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Period {
    start: Date,
    end: Date,
}

impl Period {
    /// The days from `start` to `end`, both included.
    pub fn new(start: Date, end: Date) -> Result<Self, CoreError> {
        if end < start {
            return Err(CoreError::InvalidPeriod { start, end });
        }
        Ok(Self { start, end })
    }

    /// The first day.
    pub fn start(self) -> Date {
        self.start
    }

    /// The last day.
    pub fn end(self) -> Date {
        self.end
    }

    /// The number of days, both ends included.
    pub fn days(self) -> Result<i32, CoreError> {
        let span = self
            .start
            .until(self.end)
            .map_err(|_| CoreError::DateOutOfRange)?;
        Ok(span.get_days() + 1)
    }

    /// Whether `date` falls inside the period.
    pub fn contains(self, date: Date) -> bool {
        self.start <= date && date <= self.end
    }

    /// The days both periods share, if any.
    pub fn overlap(self, other: Self) -> Option<Self> {
        Self::new(self.start.max(other.start), self.end.min(other.end)).ok()
    }

    /// The period split at calendar-month boundaries; the first and last parts
    /// may be partial.
    pub fn months(self) -> Result<Vec<Self>, CoreError> {
        let count = (i32::from(self.end.year()) - i32::from(self.start.year())) * 12
            + i32::from(self.end.month())
            - i32::from(self.start.month())
            + 1;
        let mut months = Vec::with_capacity(usize::try_from(count).unwrap_or_default());
        let mut start = self.start;
        loop {
            let month_end = start.last_of_month();
            if month_end >= self.end {
                months.push(Self {
                    start,
                    end: self.end,
                });
                return Ok(months);
            }
            months.push(Self {
                start,
                end: month_end,
            });
            start = month_end
                .tomorrow()
                .map_err(|_| CoreError::DateOutOfRange)?;
        }
    }

    /// The same range one year earlier, the growth reference. A 29 February
    /// clamps to the 28th.
    pub fn same_range_last_year(self) -> Result<Self, CoreError> {
        let shift = |date: Date| {
            date.checked_sub(1.year())
                .map_err(|_| CoreError::DateOutOfRange)
        };
        Self::new(shift(self.start)?, shift(self.end)?)
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..={}", self.start, self.end)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use jiff::{ToSpan, civil::Date};
    use proptest::prelude::*;

    use super::*;
    use crate::CoreError;

    fn period(start: (i16, i8, i8), end: (i16, i8, i8)) -> Result<Period> {
        Ok(Period::new(
            Date::new(start.0, start.1, start.2)?,
            Date::new(end.0, end.1, end.2)?,
        )?)
    }

    #[test]
    fn test_period_new_rejects_end_before_start() -> Result<()> {
        match period((2026, 2, 1), (2026, 1, 31)) {
            Err(error) => match error.downcast_ref::<CoreError>() {
                Some(CoreError::InvalidPeriod { .. }) => Ok(()),
                _ => bail!("expected InvalidPeriod, got {error}"),
            },
            Ok(period) => bail!("expected an error, got {period:?}"),
        }
    }

    #[test]
    fn test_period_single_day_has_one_day() -> Result<()> {
        assert_eq!(period((2026, 3, 5), (2026, 3, 5))?.days()?, 1);
        Ok(())
    }

    #[test]
    fn test_period_days_counts_leap_year_inclusively() -> Result<()> {
        assert_eq!(period((2024, 1, 1), (2024, 12, 31))?.days()?, 366);
        assert_eq!(period((2026, 1, 1), (2026, 12, 31))?.days()?, 365);
        Ok(())
    }

    #[test]
    fn test_period_contains_its_bounds_only() -> Result<()> {
        let range = period((2026, 4, 1), (2026, 4, 30))?;
        assert!(range.contains(Date::new(2026, 4, 1)?));
        assert!(range.contains(Date::new(2026, 4, 30)?));
        assert!(!range.contains(Date::new(2026, 3, 31)?));
        assert!(!range.contains(Date::new(2026, 5, 1)?));
        Ok(())
    }

    #[test]
    fn test_period_overlap_clips_to_common_days() -> Result<()> {
        let year = period((2026, 1, 1), (2026, 12, 31))?;
        let contract = period((2026, 7, 15), (2027, 7, 14))?;
        assert_eq!(
            year.overlap(contract),
            Some(period((2026, 7, 15), (2026, 12, 31))?)
        );
        Ok(())
    }

    #[test]
    fn test_period_overlap_of_disjoint_is_none() -> Result<()> {
        let first = period((2026, 1, 1), (2026, 1, 31))?;
        let second = period((2026, 2, 1), (2026, 2, 28))?;
        assert_eq!(first.overlap(second), None);
        Ok(())
    }

    #[test]
    fn test_period_months_clips_first_and_last_month() -> Result<()> {
        let months = period((2026, 1, 15), (2026, 3, 10))?.months()?;
        assert_eq!(
            months,
            vec![
                period((2026, 1, 15), (2026, 1, 31))?,
                period((2026, 2, 1), (2026, 2, 28))?,
                period((2026, 3, 1), (2026, 3, 10))?,
            ]
        );
        Ok(())
    }

    #[test]
    fn test_period_same_range_last_year_shifts_both_ends() -> Result<()> {
        assert_eq!(
            period((2026, 7, 1), (2027, 6, 30))?.same_range_last_year()?,
            period((2025, 7, 1), (2026, 6, 30))?
        );
        Ok(())
    }

    #[test]
    fn test_period_same_range_last_year_clamps_leap_day() -> Result<()> {
        assert_eq!(
            period((2024, 2, 29), (2024, 2, 29))?.same_range_last_year()?,
            period((2023, 2, 28), (2023, 2, 28))?
        );
        Ok(())
    }

    #[test]
    fn test_period_same_range_last_year_reports_out_of_range() -> Result<()> {
        let earliest = Period::new(Date::MIN, Date::MIN)?;
        assert_eq!(
            earliest.same_range_last_year(),
            Err(CoreError::DateOutOfRange)
        );
        Ok(())
    }

    #[test]
    fn test_period_display_shows_both_ends() -> Result<()> {
        assert_eq!(
            period((2026, 1, 1), (2026, 12, 31))?.to_string(),
            "2026-01-01..=2026-12-31"
        );
        Ok(())
    }

    /// A period of up to about three years starting between 2000 and 2099.
    fn any_period() -> impl Strategy<Value = Period> {
        (2000_i16..2100, 1_i8..=12, 1_i8..=28, 0_i64..1100).prop_filter_map(
            "valid period",
            |(year, month, day, length)| {
                let start = Date::new(year, month, day).ok()?;
                let end = start.checked_add(length.days()).ok()?;
                Period::new(start, end).ok()
            },
        )
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_period_months_partition_the_period(range in any_period()) {
            let months = range.months()?;
            prop_assert_eq!(months.first().map(|month| month.start()), Some(range.start()));
            prop_assert_eq!(months.last().map(|month| month.end()), Some(range.end()));
            let mut days = 0;
            for month in &months {
                prop_assert_eq!(month.start().first_of_month(), month.end().first_of_month());
                days += month.days()?;
            }
            for pair in months.windows(2) {
                prop_assert_eq!(pair[0].end().tomorrow()?, pair[1].start());
            }
            prop_assert_eq!(days, range.days()?);
        }

        #[test]
        fn test_period_overlap_is_symmetric_and_inside_both(
            first in any_period(), second in any_period(),
        ) {
            let overlap = first.overlap(second);
            prop_assert_eq!(overlap, second.overlap(first));
            if let Some(common) = overlap {
                prop_assert!(first.contains(common.start()) && first.contains(common.end()));
                prop_assert!(second.contains(common.start()) && second.contains(common.end()));
            }
        }

        #[test]
        fn test_period_same_range_last_year_keeps_length_within_a_day(range in any_period()) {
            let shifted = range.same_range_last_year()?;
            prop_assert!((shifted.days()? - range.days()?).abs() <= 1);
        }
    }
}
