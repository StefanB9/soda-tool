//! What had been posted by a day, and what came later.

use std::collections::{BTreeMap, HashMap};

use super::{Postings, SapInvoiced};
use crate::quarter::Quarter;

/// Up to when postings count in a closing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CutOff {
    /// The last day that counts, counted from 1970-01-01.
    pub day: u32,
    /// The day of the latest posting that is known.
    pub last_posting: u32,
}

impl CutOff {
    /// The cut-off for postings.
    pub fn new(day: u32, postings: &Postings) -> Self {
        Self {
            day,
            last_posting: postings.last_day,
        }
    }

    /// True if the postings end before it, so that some can be missing.
    pub fn is_short(self) -> bool {
        self.last_posting < self.day
    }
}

/// An invoice that was posted after the cut-off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatePosting<'a> {
    /// The posting.
    pub posting: &'a SapInvoiced,
    /// Something was invoiced for the condition and quarter before.
    pub is_correction: bool,
}

impl Postings {
    /// What was invoiced by the end of a day. Everything else stays as it is.
    #[must_use]
    pub fn until(&self, day: u32) -> Self {
        let mut known = self.clone();
        known.invoiced.retain(|one| one.day <= day);
        known
    }

    /// The invoices posted after a day for the quarters of a year up to
    /// `last`.
    pub fn later(&self, day: u32, last: Quarter) -> Vec<LatePosting<'_>> {
        let mut first: HashMap<(&str, Quarter), u32> = HashMap::new();
        for one in &self.invoiced {
            first
                .entry((&one.condition, one.quarter))
                .and_modify(|first| *first = one.day.min(*first))
                .or_insert(one.day);
        }
        self.invoiced
            .iter()
            .filter(|one| one.day > day && one.quarter.year() == last.year() && one.quarter <= last)
            .filter(|one| !one.euros.is_zero() || !one.amount.is_zero())
            .map(|posting| LatePosting {
                posting,
                is_correction: first
                    .get(&(posting.condition.as_str(), posting.quarter))
                    .is_some_and(|first| *first < posting.day),
            })
            .collect()
    }

    /// What was invoiced for each condition, quarter and currency; the day is
    /// the latest one.
    pub fn sums(&self) -> Vec<SapInvoiced> {
        let mut sums: BTreeMap<(&str, Quarter, &str), SapInvoiced> = BTreeMap::new();
        for one in &self.invoiced {
            sums.entry((&one.condition, one.quarter, &one.currency))
                .and_modify(|sum| {
                    sum.amount += one.amount;
                    sum.euros += one.euros;
                    sum.day = sum.day.max(one.day);
                })
                .or_insert_with(|| one.clone());
        }
        sums.into_values().collect()
    }
}
