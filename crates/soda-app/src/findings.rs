//! The findings of a check, and which of them the user accepted.

#[cfg(test)]
mod tests;
pub(crate) mod words;

use soda_core::{Acceptance, Check, Finding, Group, Quarter};
use soda_store::Accepted;

/// The lists of findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FindingTab {
    /// A condition's amount is or may be wrong.
    Affects,
    /// A sheet is older than its source.
    Outdated,
    /// No condition depends on it.
    Harmless,
    /// The user accepted it for this quarter.
    Accepted,
}

impl FindingTab {
    /// All of them, in order.
    pub(crate) const ALL: [Self; 4] = [
        Self::Affects,
        Self::Outdated,
        Self::Harmless,
        Self::Accepted,
    ];
}

/// Where a finding stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing<'a> {
    /// Never accepted.
    New,
    /// Accepted in an earlier quarter.
    Before(&'a Accepted),
    /// Accepted in this quarter, but it got worse.
    Worse(&'a Accepted),
    /// Accepted for this quarter.
    Accepted(&'a Accepted),
}

impl<'a> Standing<'a> {
    /// Where something stands in a quarter; `accepted` has the latest quarter
    /// first.
    pub(crate) fn of(accepted: &'a [Accepted], quarter: Quarter, now: &Acceptance) -> Self {
        // The workbook can be an older copy than the last one accepted.
        let latest = accepted
            .iter()
            .find(|accepted| accepted.finding.key == now.key && accepted.quarter <= quarter);
        match latest {
            None => Self::New,
            Some(accepted) if accepted.quarter < quarter => Self::Before(accepted),
            Some(accepted) if accepted.finding.covers(now) => Self::Accepted(accepted),
            Some(accepted) => Self::Worse(accepted),
        }
    }
}

/// The findings of one check.
#[derive(Debug, Clone)]
pub(crate) struct FindingList {
    findings: Vec<Finding>,
    quarter: Quarter,
    /// The latest quarter first.
    accepted: Vec<Accepted>,
}

impl FindingList {
    /// The findings of a check; `today` counts if the workbook does not say
    /// which quarter it is set to.
    pub(crate) fn new(check: Check, today: Quarter, accepted: Vec<Accepted>) -> Self {
        Self {
            findings: check.findings,
            quarter: check.quarter.unwrap_or(today),
            accepted,
        }
    }

    /// The quarter findings are accepted for.
    pub(crate) fn quarter(&self) -> Quarter {
        self.quarter
    }

    /// A finding by its position.
    pub(crate) fn get(&self, index: usize) -> Option<&Finding> {
        self.findings.get(index)
    }

    /// Takes over what the database has now.
    pub(crate) fn set_accepted(&mut self, accepted: Vec<Accepted>) {
        self.accepted = accepted;
    }

    /// Where a finding stands.
    pub(crate) fn standing(&self, finding: &Finding) -> Standing<'_> {
        Standing::of(&self.accepted, self.quarter, &finding.acceptance())
    }

    /// The positions of a list's findings.
    pub(crate) fn shown(&self, tab: FindingTab) -> Vec<usize> {
        self.findings
            .iter()
            .enumerate()
            .filter(|(_, finding)| self.tab_of(finding) == tab)
            .map(|(index, _)| index)
            .collect()
    }

    fn tab_of(&self, finding: &Finding) -> FindingTab {
        match (self.standing(finding), finding.group()) {
            (Standing::Accepted(_), _) => FindingTab::Accepted,
            (_, Group::Harmless) => FindingTab::Harmless,
            (_, Group::Outdated) => FindingTab::Outdated,
            (_, Group::Affects) => FindingTab::Affects,
        }
    }

    /// What to save when the user accepts a finding.
    pub(crate) fn acceptance(&self, index: usize, reason: &str, day: u32) -> Option<Accepted> {
        let reason = reason.trim();
        let finding = self.get(index).filter(|_| !reason.is_empty())?;
        Some(Accepted {
            quarter: self.quarter,
            finding: finding.acceptance(),
            reason: reason.to_owned(),
            day,
        })
    }
}
