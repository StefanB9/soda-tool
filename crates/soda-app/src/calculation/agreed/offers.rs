//! Agreements of another year that may apply in the workbook's.

use std::collections::BTreeSet;

use soda_store::AgreementId;

use super::{CalculationList, Form, Kind, maximum_form};

/// An agreement of another year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) id: AgreementId,
    pub(crate) kind: Kind,
    /// The supplier of its first condition.
    pub(crate) supplier: String,
    pub(crate) form: Form,
    /// Its conditions that do not count in the workbook.
    pub(crate) missing: Vec<String>,
}

impl CalculationList {
    /// What is not decided for the workbook's year.
    pub(crate) fn offers(&self) -> Vec<Offer> {
        let missing = |members: &BTreeSet<String>| {
            let known: BTreeSet<String> = self
                .members(members)
                .map(soda_core::Calculated::member)
                .collect();
            members.difference(&known).cloned().collect()
        };
        let levels = self.offers.groups.iter().map(|(id, group)| Offer {
            id: AgreementId::Levels(*id),
            kind: Kind::Levels,
            supplier: self.supplier(&group.members),
            form: self.levels_form(group),
            missing: missing(&group.members),
        });
        let maximums = self.offers.maximums.iter().map(|(id, maximum)| Offer {
            id: AgreementId::Maximum(*id),
            kind: Kind::Maximum,
            supplier: self.supplier(&maximum.members),
            form: maximum_form(maximum),
            missing: missing(&maximum.members),
        });
        levels.chain(maximums).collect()
    }

    /// The year they are from.
    pub(crate) fn offered_year(&self) -> u16 {
        self.offers.year
    }
}
