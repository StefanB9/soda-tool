//! The conditions calculated again, and which differences the user accepted.

pub(crate) mod agreed;
#[cfg(test)]
mod tests;
pub(crate) mod words;

use std::{cmp::Reverse, collections::BTreeSet};

use soda_core::{Calculated, Calculation, Quarter};
use soda_store::{Accepted, Offers, Recorded};

use crate::findings::Standing;

/// The lists of conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CalculationTab {
    /// The app and Excel disagree.
    Different,
    /// The app has no result.
    Unclear,
    /// The user accepted the difference for this quarter.
    Accepted,
    /// The app and Excel agree.
    Same,
}

impl CalculationTab {
    /// All of them, in order.
    pub(crate) const ALL: [Self; 4] = [Self::Different, Self::Unclear, Self::Accepted, Self::Same];
}

/// The conditions of one workbook.
#[derive(Debug, Clone)]
pub(crate) struct CalculationList {
    /// Every condition on its own.
    calculation: Calculation,
    /// Which of them belong together.
    recorded: Recorded,
    /// Those of another year that are not decided.
    offers: Offers,
    /// With what was recorded; the largest difference first.
    conditions: Vec<Calculated>,
    quarter: Quarter,
    /// The latest quarter first.
    accepted: Vec<Accepted>,
}

impl CalculationList {
    /// The conditions of a workbook; `today` counts if it does not say which
    /// quarter it is set to.
    pub(crate) fn new(
        mut calculation: Calculation,
        today: Quarter,
        accepted: Vec<Accepted>,
        recorded: Recorded,
    ) -> Self {
        let quarter = *calculation.quarter.get_or_insert(today);
        let mut list = Self {
            calculation,
            recorded: Recorded::default(),
            offers: Offers::default(),
            conditions: Vec::new(),
            quarter,
            accepted,
        };
        list.set_recorded(recorded);
        list
    }

    /// Calculates again with what the database has now.
    pub(crate) fn set_recorded(&mut self, recorded: Recorded) {
        let mut conditions = self.calculation.with(&recorded.agreements());
        // Without an amount it can be anything, so it comes first.
        conditions.sort_by_cached_key(|condition| {
            let effect = condition.effect().map(|effect| effect.abs());
            (effect.is_some(), Reverse(effect))
        });
        self.conditions = conditions;
        self.recorded = recorded;
    }

    /// Takes over what the database has of another year.
    pub(crate) fn set_offers(&mut self, offers: Offers) {
        self.offers = offers;
    }

    /// The quarter differences are accepted for.
    pub(crate) fn quarter(&self) -> Quarter {
        self.quarter
    }

    /// A condition by its position.
    pub(crate) fn get(&self, index: usize) -> Option<&Calculated> {
        self.conditions.get(index)
    }

    /// Takes over what the database has now.
    pub(crate) fn set_accepted(&mut self, accepted: Vec<Accepted>) {
        self.accepted = accepted;
    }

    /// Where a condition's difference stands.
    pub(crate) fn standing(&self, condition: &Calculated) -> Standing<'_> {
        Standing::of(&self.accepted, self.quarter, &condition.acceptance())
    }

    /// The positions of a list's conditions.
    pub(crate) fn shown(&self, tab: CalculationTab) -> Vec<usize> {
        self.conditions
            .iter()
            .enumerate()
            .filter(|(_, condition)| self.tab_of(condition) == tab)
            .map(|(index, _)| index)
            .collect()
    }

    fn tab_of(&self, condition: &Calculated) -> CalculationTab {
        if !condition.differs() {
            CalculationTab::Same
        } else if matches!(self.standing(condition), Standing::Accepted(_)) {
            CalculationTab::Accepted
        } else if condition.app.is_err() {
            CalculationTab::Unclear
        } else {
            CalculationTab::Different
        }
    }

    /// The numbers of the conditions with a difference nobody accepted.
    pub(crate) fn unconfirmed(&self) -> BTreeSet<String> {
        self.conditions
            .iter()
            .filter(|condition| {
                matches!(
                    self.tab_of(condition),
                    CalculationTab::Different | CalculationTab::Unclear
                )
            })
            .map(|condition| condition.id.clone())
            .collect()
    }

    /// What to save when the user accepts a difference.
    pub(crate) fn acceptance(&self, index: usize, reason: &str, day: u32) -> Option<Accepted> {
        let reason = reason.trim();
        let condition = self.get(index).filter(|_| !reason.is_empty())?;
        condition.differs().then(|| Accepted {
            quarter: self.quarter,
            finding: condition.acceptance(),
            reason: reason.to_owned(),
            day,
        })
    }
}
