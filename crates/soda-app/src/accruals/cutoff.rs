//! Which postings count in a closing, and what came after them.

use std::cmp::Reverse;

use rust_decimal::Decimal;
use soda_core::{CutOff, Month, OutputBook, Quarter, SapInvoiced};

use super::{AccrualList, Remembered, fits};
use crate::invoices::Invoices;

/// An invoice that was posted after the cut-off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LateLine {
    /// The condition's supplier; empty if the workbook has no such condition.
    pub(crate) supplier: String,
    pub(crate) posting: SapInvoiced,
    /// Something was invoiced for the condition and quarter before.
    pub(crate) is_correction: bool,
}

/// What was posted after a day for the quarters up to the closing's:
/// corrections first, then the largest.
pub(super) fn late_lines(
    book: &OutputBook,
    invoices: &Invoices,
    day: u32,
    quarter: Quarter,
) -> Vec<LateLine> {
    let Some(postings) = invoices.postings() else {
        return Vec::new();
    };
    let mut lines: Vec<_> = postings
        .later(day, quarter)
        .into_iter()
        .map(|late| {
            let id = invoices.counts_for(&late.posting.condition, late.posting.quarter);
            let condition = book.conditions.iter().find(|one| one.id == id);
            LateLine {
                supplier: condition.map_or_else(String::new, |one| one.supplier.clone()),
                posting: late.posting.clone(),
                is_correction: late.is_correction,
            }
        })
        .collect();
    lines.sort_by_key(|line| (!line.is_correction, Reverse(line.posting.euros.abs())));
    lines
}

impl Remembered {
    /// Up to when postings count; `None` without postings.
    pub(super) fn cut_off(&self, month: Month) -> Option<CutOff> {
        let day = self.chosen_day.or_else(|| Some(month.days()?.1))?;
        Some(CutOff::new(day, self.invoices.postings()?))
    }
}

impl AccrualList {
    /// Up to when postings count; `None` without postings.
    pub(crate) fn cut_off(&self) -> Option<CutOff> {
        self.cut_off
    }

    /// What the books had at the cut-off for conditions that the workbook does
    /// not count.
    pub(crate) fn strangers(&self) -> Vec<SapInvoiced> {
        self.counted.postings().map_or_else(Vec::new, |postings| {
            postings.without_condition(&self.book, &self.counted.links)
        })
    }

    /// The euros of those.
    pub(crate) fn strangers_total(&self) -> Decimal {
        self.strangers().iter().map(|one| one.euros).sum()
    }

    /// What the books had at the cut-off in another currency than the
    /// condition's.
    pub(crate) fn foreign(&self) -> Vec<SapInvoiced> {
        self.counted.postings().map_or_else(Vec::new, |postings| {
            postings.in_other_currency(&self.book, &self.counted.links)
        })
    }

    /// The postings after the cut-off that fit the search.
    pub(crate) fn later(&self, search: &str) -> Vec<&LateLine> {
        self.later
            .iter()
            .filter(|line| fits(search, &[&line.posting.condition, &line.supplier]))
            .collect()
    }
}
