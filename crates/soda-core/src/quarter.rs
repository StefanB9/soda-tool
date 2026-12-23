//! Calendar quarters.

use std::fmt;

/// A calendar quarter. Earlier quarters are smaller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Quarter {
    year: u16,
    /// 1 to 4.
    number: u8,
}

impl Quarter {
    /// Quarter `number` (1 to 4) of a year.
    pub fn new(year: u16, number: u8) -> Option<Self> {
        (1..=4).contains(&number).then_some(Self { year, number })
    }

    /// The quarter that a month (1 to 12) lies in.
    pub fn of_month(year: u16, month: u8) -> Option<Self> {
        (1..=12)
            .contains(&month)
            .then(|| Self::new(year, month.div_ceil(3)))
            .flatten()
    }

    /// The year.
    pub fn year(self) -> u16 {
        self.year
    }

    /// The number, 1 to 4.
    pub fn number(self) -> u8 {
        self.number
    }

    /// The quarters of the same year before this one, in order.
    pub fn earlier_in_year(self) -> impl Iterator<Item = Self> {
        (1..self.number).map(move |number| Self { number, ..self })
    }

    /// Its months, 1 to 12.
    pub fn months(self) -> [u8; 3] {
        let last = self.number * 3;
        [last - 2, last - 1, last]
    }
}

impl fmt::Display for Quarter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Q{} {}", self.number, self.year)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;

    #[test]
    fn test_quarter_new_accepts_one_to_four() {
        assert_eq!(Quarter::new(2026, 0), None);
        assert_eq!(Quarter::new(2026, 5), None);
        assert!(Quarter::new(2026, 4).is_some());
    }

    #[test]
    fn test_quarter_of_month_and_months_agree() -> Result<()> {
        for month in 1..=12 {
            let quarter = Quarter::of_month(2026, month).context("a valid month")?;
            assert!(quarter.months().contains(&month), "{month}");
        }
        assert_eq!(Quarter::of_month(2026, 0), None);
        assert_eq!(Quarter::of_month(2026, 13), None);
        Ok(())
    }

    #[test]
    fn test_quarter_orders_and_lists_earlier_ones() -> Result<()> {
        let third = Quarter::new(2026, 3).context("a valid quarter")?;
        let earlier: Vec<_> = third.earlier_in_year().map(|q| q.to_string()).collect();
        assert_eq!(earlier, ["Q1 2026", "Q2 2026"]);
        assert!(Quarter::new(2025, 4) < Some(third));
        assert_eq!((third.year(), third.number()), (2026, 3));
        Ok(())
    }
}
