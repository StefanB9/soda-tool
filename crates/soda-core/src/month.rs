//! Calendar months: the unit every imported figure is booked to.

use std::{fmt, str::FromStr};

use jiff::civil::Date;

use crate::{CoreError, Period};

/// A calendar month of a year between 1 and 9999.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Month {
    year: i16,
    month: i8,
}

impl Month {
    /// Month `month` (1 to 12) of `year` (1 to 9999).
    pub fn new(year: i16, month: i8) -> Result<Self, CoreError> {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
            return Err(CoreError::InvalidMonth { year, month });
        }
        Ok(Self { year, month })
    }

    /// The month a date falls in.
    pub fn containing(date: Date) -> Self {
        Self {
            year: date.year(),
            month: date.month(),
        }
    }

    /// The year.
    pub fn year(self) -> i16 {
        self.year
    }

    /// The month of the year, 1 to 12.
    pub fn month(self) -> i8 {
        self.month
    }

    /// The month's days, first to last.
    pub fn period(self) -> Result<Period, CoreError> {
        let first = Date::new(self.year, self.month, 1).map_err(|_| CoreError::DateOutOfRange)?;
        Period::new(first, first.last_of_month())
    }

    /// The following month.
    pub fn next(self) -> Result<Self, CoreError> {
        if self.month == 12 {
            Self::new(self.year + 1, 1).map_err(|_| CoreError::DateOutOfRange)
        } else {
            Self::new(self.year, self.month + 1)
        }
    }
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

impl FromStr for Month {
    type Err = CoreError;

    /// Parses `YYYY-MM`.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || CoreError::InvalidInput(format!("not a month: {text:?}"));
        let (year, month) = text.split_once('-').ok_or_else(invalid)?;
        let digits = |part: &str, len: usize| {
            part.len() == len && part.bytes().all(|byte| byte.is_ascii_digit())
        };
        if !digits(year, 4) || !digits(month, 2) {
            return Err(invalid());
        }
        let year = year.parse().map_err(|_| invalid())?;
        let month = month.parse().map_err(|_| invalid())?;
        Self::new(year, month).map_err(|_| invalid())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use jiff::civil::Date;
    use proptest::prelude::*;

    use super::*;
    use crate::{CoreError, test_support::property};

    #[test]
    fn test_month_new_accepts_calendar_months() -> Result<()> {
        let month = Month::new(2026, 3)?;
        assert_eq!((month.year(), month.month()), (2026, 3));
        Ok(())
    }

    #[test]
    fn test_month_new_rejects_out_of_range() {
        for (year, month) in [(2026, 0), (2026, 13), (-1, 1), (10_000, 1)] {
            assert_eq!(
                Month::new(year, month),
                Err(CoreError::InvalidMonth { year, month })
            );
        }
    }

    #[test]
    fn test_month_period_covers_the_whole_month() -> Result<()> {
        let period = Month::new(2028, 2)?.period()?;
        assert_eq!(period.start(), Date::new(2028, 2, 1)?);
        assert_eq!(period.end(), Date::new(2028, 2, 29)?);
        Ok(())
    }

    #[test]
    fn test_month_containing_takes_year_and_month() -> Result<()> {
        assert_eq!(
            Month::containing(Date::new(2026, 12, 31)?),
            Month::new(2026, 12)?
        );
        Ok(())
    }

    #[test]
    fn test_month_next_rolls_over_the_year() -> Result<()> {
        assert_eq!(Month::new(2026, 12)?.next()?, Month::new(2027, 1)?);
        assert_eq!(Month::new(2026, 5)?.next()?, Month::new(2026, 6)?);
        match Month::new(9999, 12)?.next() {
            Err(CoreError::DateOutOfRange) => Ok(()),
            other => bail!("expected DateOutOfRange, got {other:?}"),
        }
    }

    #[test]
    fn test_month_display_and_parse_are_iso() -> Result<()> {
        let month = Month::new(2026, 3)?;
        assert_eq!(month.to_string(), "2026-03");
        assert_eq!("2026-03".parse::<Month>()?, month);
        Ok(())
    }

    #[test]
    fn test_month_parse_rejects_other_shapes() {
        for text in ["2026-3", "2026/03", "03.2026", "2026-13", "", "abcd-ef"] {
            assert_eq!(
                text.parse::<Month>(),
                Err(CoreError::InvalidInput(format!("not a month: {text:?}"))),
                "{text}"
            );
        }
    }

    #[test]
    fn test_month_orders_chronologically() -> Result<()> {
        assert!(Month::new(2025, 12)? < Month::new(2026, 1)?);
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_month_round_trips_through_text_and_dates(year in 1_i16..=9998, month in 1_i8..=12) {
            property((|| {
                let original = Month::new(year, month)?;
                assert_eq!(original.to_string().parse::<Month>()?, original);
                let period = original.period()?;
                assert_eq!(Month::containing(period.start()), original);
                assert_eq!(Month::containing(period.end()), original);
                assert_eq!(Month::containing(period.end().tomorrow()?), original.next()?);
                Ok(())
            })())?;
        }
    }
}
