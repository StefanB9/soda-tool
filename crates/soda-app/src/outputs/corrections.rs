//! Why invoiced amounts changed.

use std::collections::BTreeSet;

use soda_core::{Hold, OutputItem, Progress, Quarter};
use soda_store::{Correction, SavedCorrection};

use super::{OutputList, OutputTab, tab_of};

/// What is known about why an amount changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason<'a> {
    /// Nothing.
    Missing,
    /// A reason for another amount, or in a file that was not used.
    Before(&'a str),
    /// The reason for this change.
    Given(&'a str),
}

/// How a correction reaches accounting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Billed<'a> {
    /// In the file with this name.
    In(&'a str),
    /// In a file that never went to accounting.
    NotUsed(&'a str),
    /// Nothing is left to bill, so no file has it.
    ByAccounting,
}

/// A line of the corrections.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CorrectionLine<'a> {
    pub(crate) correction: &'a Correction,
    pub(crate) billed: Billed<'a>,
}

impl OutputList {
    /// Takes what the database remembers.
    pub(crate) fn set_corrections(&mut self, corrections: Vec<SavedCorrection>) {
        self.corrections = corrections;
    }

    /// Why an amount changed.
    pub(crate) fn reason(&self, index: usize) -> Reason<'_> {
        let Some((item, condition)) = self.line(index) else {
            return Reason::Missing;
        };
        let last = self.corrections.iter().rev().find(|saved| {
            saved.correction.condition == condition.id
                && saved.correction.quarter == item.quarter
                && !matches!(self.billed(saved), Some(Billed::In(_)))
        });
        let Some(SavedCorrection { file, correction }) = last else {
            return Reason::Missing;
        };
        let same = item.invoiced == Some(correction.before) && item.due == Some(correction.after);
        if file.is_none() && same {
            Reason::Given(&correction.reason)
        } else {
            Reason::Before(&correction.reason)
        }
    }

    /// True if the user can tick the amount: a changed one needs a reason.
    pub(crate) fn can_tick(&self, index: usize) -> bool {
        !self.needs_reason(index) || matches!(self.reason(index), Reason::Given(_))
    }

    /// True if the user should say why the amount changed.
    pub(crate) fn needs_reason(&self, index: usize) -> bool {
        self.line(index).is_some_and(|(item, _)| is_corrected(item))
    }

    /// The changed amounts of the same condition, this one included.
    pub(crate) fn changed_quarters(&self, index: usize) -> Vec<usize> {
        let Some((item, _)) = self.line(index) else {
            return Vec::new();
        };
        (0..self.items.len())
            .filter(|&other| {
                self.line(other)
                    .is_some_and(|(line, _)| line.condition == item.condition && is_corrected(line))
            })
            .collect()
    }

    /// What to remember if the user gives this reason; `None` without a
    /// reason or a change.
    pub(crate) fn correction(&self, index: usize, reason: &str, day: u32) -> Option<Correction> {
        let (item, condition) = self.line(index)?;
        let reason = reason.trim();
        if reason.is_empty() || !is_corrected(item) {
            return None;
        }
        Some(Correction {
            condition: condition.id.clone(),
            supplier: condition.supplier.clone(),
            currency: condition.currency.clone(),
            quarter: item.quarter,
            before: item.invoiced?,
            after: item.due?,
            reason: reason.to_owned(),
            day,
        })
    }

    /// The corrections of a quarter, or all of them; `search` narrows them
    /// down to a supplier, a condition or a reason.
    pub(crate) fn corrections(
        &self,
        quarter: Option<Quarter>,
        search: &str,
    ) -> Vec<CorrectionLine<'_>> {
        let search = search.trim().to_lowercase();
        self.corrections
            .iter()
            .filter(|SavedCorrection { correction, .. }| {
                quarter.is_none_or(|quarter| quarter == correction.quarter)
                    && [
                        &correction.supplier,
                        &correction.condition,
                        &correction.reason,
                    ]
                    .iter()
                    .any(|text| text.to_lowercase().contains(&search))
            })
            .filter_map(|saved| {
                Some(CorrectionLine {
                    correction: &saved.correction,
                    billed: self.billed(saved)?,
                })
            })
            .collect()
    }

    /// The quarters with corrections.
    pub(crate) fn corrected_quarters(&self) -> Vec<Quarter> {
        let quarters: BTreeSet<Quarter> = self
            .corrections(None, "")
            .iter()
            .map(|line| line.correction.quarter)
            .collect();
        quarters.into_iter().collect()
    }

    /// `None` as long as a file still has to bill it.
    fn billed(&self, saved: &SavedCorrection) -> Option<Billed<'_>> {
        let Some(id) = saved.file else {
            return saved
                .correction
                .after
                .is_zero()
                .then_some(Billed::ByAccounting);
        };
        let output = self.files.iter().find(|output| output.id == id)?;
        let name = output.file.name.as_str();
        Some(if output.used {
            Billed::In(name)
        } else {
            Billed::NotUsed(name)
        })
    }
}

fn is_corrected(item: &OutputItem) -> bool {
    tab_of(item) == OutputTab::Changed || item.state == Progress::Held(Hold::NothingLeft)
}
