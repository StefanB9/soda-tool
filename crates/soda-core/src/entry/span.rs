//! The time that a condition with an invoice date is for.

use super::{EntryDraft, EntryField, read::read_day};
use crate::calendar::{date, day, day_text, last_day};

/// A time that contains the invoice date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// Its month.
    Month,
    /// Its quarter.
    Quarter,
    /// Its half of the year.
    HalfYear,
    /// From the first of January to the end of its month.
    YearToDate,
}

impl Span {
    /// All of them, the shortest first.
    pub const ALL: [Self; 4] = [Self::Month, Self::Quarter, Self::HalfYear, Self::YearToDate];

    /// Its name for the user.
    pub fn name(self) -> &'static str {
        match self {
            Self::Month => "Month",
            Self::Quarter => "Quarter",
            Self::HalfYear => "Half-year",
            Self::YearToDate => "Year to date",
        }
    }

    /// The first and the last day around a day.
    fn around(self, due: u32) -> Option<(u32, u32)> {
        let (year, month, _) = date(due)?;
        let end = |months: u8| month.div_ceil(months) * months;
        let (first, last) = match self {
            Self::Month => (month, month),
            Self::Quarter => (end(3) - 2, end(3)),
            Self::HalfYear => (end(6) - 5, end(6)),
            Self::YearToDate => (1, month),
        };
        Some((day(year, first, 1)?, last_day(year, last)?))
    }
}

impl EntryDraft {
    /// The first and the last day of a time around the date of a one-off;
    /// `None` if it has no such date.
    pub fn days_of(&self, span: Span) -> Option<[(EntryField, String); 2]> {
        let due = self.get(EntryField::Due).and_then(read_day)?;
        let (from, until) = span
            .around(due)
            .filter(|_| self.is(EntryField::Invoicing, "one-off"))?;
        Some([
            (EntryField::From, day_text(from)),
            (EntryField::Until, day_text(until)),
        ])
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};
    use proptest::prelude::*;

    use super::*;

    fn draft(due: &str) -> EntryDraft {
        let mut draft = EntryDraft::default();
        draft.set(EntryField::Invoicing, "one-off");
        draft.set(EntryField::Due, due);
        draft
    }

    #[test]
    fn test_days_of_every_span() -> Result<()> {
        for (span, due, from, until) in [
            (Span::Month, "30.06.2026", "01.06.2026", "30.06.2026"),
            (Span::Quarter, "15.05.2026", "01.04.2026", "30.06.2026"),
            (Span::HalfYear, "30.06.2026", "01.01.2026", "30.06.2026"),
            (Span::HalfYear, "31.12.2026", "01.07.2026", "31.12.2026"),
            (Span::YearToDate, "31.12.2026", "01.01.2026", "31.12.2026"),
            (Span::YearToDate, "10.02.2028", "01.01.2028", "29.02.2028"),
        ] {
            let days = draft(due).days_of(span).context("no days")?;
            let days = days.map(|(_, day)| day);
            assert_eq!(days, [from, until], "{} of {due}", span.name());
        }
        Ok(())
    }

    #[test]
    fn test_days_need_the_date_of_a_one_off() {
        assert_eq!(draft("soon").days_of(Span::Month), None);
        let mut other = draft("30.06.2026");
        other.set(EntryField::Invoicing, "quarterly");
        assert_eq!(other.days_of(Span::Month), None);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_every_span_contains_the_date(due in 18_000_u32..30_000) {
            for span in Span::ALL {
                let days = span.around(due);
                prop_assert!(days.is_some_and(|(from, until)| from <= due && due <= until));
            }
        }
    }
}
