//! The findings of a check, and which of them the user accepted.

#[cfg(test)]
mod tests;
pub(crate) mod words;

use std::collections::BTreeSet;

use rust_decimal::Decimal;
use soda_core::{Acceptance, Cause, Check, Finding, Group, Quarter};
use soda_store::Accepted;

/// The lists of findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FindingTab {
    /// A condition's amount is or may be wrong.
    Affects,
    /// An entry is probably a typing mistake.
    Unusual,
    /// A sheet is older than its source.
    Outdated,
    /// No condition depends on it.
    Harmless,
    /// The user accepted it for this quarter.
    Accepted,
}

impl FindingTab {
    /// All of them, in order.
    pub(crate) const ALL: [Self; 5] = [
        Self::Affects,
        Self::Unusual,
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
    /// True if it is accepted for this quarter.
    pub(crate) fn is_accepted(self) -> bool {
        matches!(self, Self::Accepted(_))
    }

    /// What was accepted before, if anything.
    pub(crate) fn accepted(self) -> Option<&'a Accepted> {
        match self {
            Self::New => None,
            Self::Before(old) | Self::Worse(old) | Self::Accepted(old) => Some(old),
        }
    }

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
    /// The high discounts that were confirmed on this page.
    confirmed: BTreeSet<usize>,
}

impl FindingList {
    /// The findings of a check; `today` counts if the workbook does not say
    /// which quarter it is set to.
    pub(crate) fn new(check: Check, today: Quarter, accepted: Vec<Accepted>) -> Self {
        Self {
            findings: check.findings,
            quarter: check.quarter.unwrap_or(today),
            accepted,
            confirmed: BTreeSet::new(),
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

    /// The condition and percentage of a high discount.
    pub(crate) fn discount(&self, index: usize) -> Option<(String, Decimal)> {
        match &self.get(index)?.cause {
            Cause::HighDiscount {
                condition, percent, ..
            } => Some((condition.clone(), *percent)),
            _ => None,
        }
    }

    /// True if the user confirmed this high discount.
    pub(crate) fn is_confirmed(&self, index: usize) -> bool {
        self.confirmed.contains(&index)
    }

    /// Notes whether the user confirmed a high discount.
    pub(crate) fn set_confirmed(&mut self, index: usize, confirmed: bool) {
        if confirmed {
            self.confirmed.insert(index);
        } else {
            self.confirmed.remove(&index);
        }
    }

    /// Where a finding stands as a whole.
    pub(crate) fn standing(&self, finding: &Finding) -> Standing<'_> {
        Standing::of(&self.accepted, self.quarter, &finding.acceptance())
    }

    /// Where each condition of a finding stands, the open ones first; empty if
    /// it is accepted as a whole.
    pub(crate) fn conditions<'a>(&'a self, finding: &'a Finding) -> Vec<(&'a str, Standing<'a>)> {
        if !finding.is_by_condition() {
            return Vec::new();
        }
        let mut found: Vec<_> = finding
            .members
            .iter()
            .map(|member| {
                let now = finding.member_acceptance(member);
                let standing = Standing::of(&self.accepted, self.quarter, &now);
                (member.as_str(), standing)
            })
            .collect();
        found.sort_by_key(|(_, standing)| standing.is_accepted());
        found
    }

    /// What the list says about a finding's state.
    pub(crate) fn state(&self, finding: &Finding) -> Option<String> {
        let conditions = self.conditions(finding);
        let before = |standing: &Standing<'_>| match standing {
            Standing::New | Standing::Accepted(_) => None,
            Standing::Before(_) => Some("Accepted before".to_owned()),
            Standing::Worse(_) => Some("Got worse".to_owned()),
        };
        if conditions.is_empty() {
            return before(&self.standing(finding));
        }
        let accepted = |(_, standing): &&(&str, Standing<'_>)| standing.is_accepted();
        let done = conditions.iter().filter(accepted).count();
        let open = conditions.len() - done;
        if done > 0 && open > 0 {
            return Some(format!("{open} of {} open", conditions.len()));
        }
        conditions.iter().find_map(|(_, standing)| before(standing))
    }

    fn is_accepted(&self, finding: &Finding) -> bool {
        if finding.is_by_condition() {
            let conditions = self.conditions(finding);
            return conditions
                .iter()
                .all(|(_, standing)| standing.is_accepted());
        }
        self.standing(finding).is_accepted()
    }

    /// The positions of a list's findings.
    pub(crate) fn shown(&self, tab: FindingTab) -> Vec<usize> {
        self.findings
            .iter()
            .enumerate()
            .filter(|(index, finding)| self.tab_of(*index, finding) == tab)
            .map(|(index, _)| index)
            .collect()
    }

    fn tab_of(&self, index: usize, finding: &Finding) -> FindingTab {
        if self.is_confirmed(index) {
            return FindingTab::Accepted;
        }
        if self.is_accepted(finding) {
            return FindingTab::Accepted;
        }
        match finding.group() {
            Group::Harmless => FindingTab::Harmless,
            Group::Outdated => FindingTab::Outdated,
            Group::Unusual => FindingTab::Unusual,
            Group::Affects => FindingTab::Affects,
        }
    }

    /// What to save when the user accepts some conditions of a finding.
    pub(crate) fn condition_acceptances(
        &self,
        index: usize,
        conditions: &BTreeSet<String>,
        reason: &str,
        day: u32,
    ) -> Vec<Accepted> {
        let reason = reason.trim();
        let Some(finding) = self.get(index).filter(|_| !reason.is_empty()) else {
            return Vec::new();
        };
        conditions
            .intersection(&finding.members)
            .map(|condition| Accepted {
                quarter: self.quarter,
                finding: finding.member_acceptance(condition),
                reason: reason.to_owned(),
                day,
            })
            .collect()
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
