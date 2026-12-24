//! The days a condition's amount is for.

use std::fmt;

use crate::{calculate::Invoicing, calendar, quarter::Quarter};

/// A first and a last day, counted from 1970-01-01. Written as
/// `DDMMYYYYDDMMYYYY`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    /// The first day.
    pub from: u32,
    /// The last day.
    pub until: u32,
}

impl Period {
    /// The period of an amount invoiced after `quarter`; `None` for a one-off,
    /// whose period only the workbook knows.
    pub(super) fn of(invoicing: Invoicing, quarter: Quarter) -> Option<Self> {
        let last = quarter.number() * 3;
        let months = match invoicing {
            Invoicing::Quarterly => 3,
            Invoicing::BiAnnually => 6,
            Invoicing::Annually => 12,
            Invoicing::OneOff(_) => return None,
        };
        let year = quarter.year();
        Some(Self {
            from: calendar::day(year, last.checked_sub(months)? + 1, 1)?,
            until: calendar::last_day(year, last)?,
        })
    }

    /// Reads what [`Display`](fmt::Display) writes.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let number = |at: usize, length: usize| {
            let digits = text.get(at..at + length)?;
            digits
                .bytes()
                .all(|byte| byte.is_ascii_digit())
                .then_some(())?;
            digits.parse::<u16>().ok()
        };
        let day = |at: usize| {
            let short = |at| u8::try_from(number(at, 2)?).ok();
            calendar::day(number(at + 4, 4)?, short(at + 2)?, short(at)?)
        };
        (text.len() == 16)
            .then(|| {
                let (from, until) = (day(0)?, day(8)?);
                (from <= until).then_some(Self { from, until })
            })
            .flatten()
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for day in [self.from, self.until] {
            let (year, month, day) = calendar::date(day).unwrap_or_default();
            write!(f, "{day:02}{month:02}{year:04}")?;
        }
        Ok(())
    }
}
