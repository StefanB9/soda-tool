//! Conditions that were split into several rows, while their invoices keep the
//! old number.

use std::collections::HashMap;

use rust_decimal::Decimal;

use super::Postings;
use crate::{
    output::{Billed, OutputBook, OutputCondition, cents, is_rounding},
    quarter::Quarter,
};

/// The invoices of one condition for a quarter count for another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitLink {
    /// The number on the invoices.
    pub from: String,
    /// The quarter.
    pub quarter: Quarter,
    /// The condition they count for.
    pub to: String,
    /// Why.
    pub note: String,
}

/// The condition that invoices with this number count for.
pub(super) fn target<'a>(links: &'a [SplitLink], id: &'a str, quarter: Quarter) -> &'a str {
    links
        .iter()
        .find(|link| link.from == id && link.quarter == quarter)
        .map_or(id, |link| &link.to)
}

/// Lets the lines of earlier files count for the linked conditions.
pub fn follow_links(files: &mut [Vec<Billed>], links: &[SplitLink]) {
    for line in files.iter_mut().flatten() {
        let to = target(links, &line.condition, line.quarter);
        if to != line.condition {
            line.condition = to.to_owned();
        }
    }
}

impl OutputBook {
    /// The book with what SAP has posted instead of the workbook's invoiced
    /// amounts, if it is known, and with the links. `rate` has the units of
    /// a condition's currency for one euro.
    #[must_use]
    pub fn with_invoiced(
        &self,
        postings: Option<&Postings>,
        links: &[SplitLink],
        rate: impl Fn(&str) -> Option<Decimal>,
    ) -> Self {
        let currencies: HashMap<&str, &str> = self
            .conditions
            .iter()
            .map(|condition| (condition.id.as_str(), condition.currency.as_str()))
            .collect();
        let mut sums: HashMap<(&str, Quarter), Decimal> = HashMap::new();
        let mut add = |id, quarter, amount: Decimal| {
            *sums
                .entry((target(links, id, quarter), quarter))
                .or_default() += amount;
        };
        if let Some(postings) = postings {
            for one in &postings.invoiced {
                let id = target(links, &one.condition, one.quarter);
                let same = currencies.get(id) == Some(&one.currency.as_str());
                let exchanged = rate(id).filter(|_| !same).map(|rate| one.euros * rate);
                add(&one.condition, one.quarter, exchanged.unwrap_or(one.amount));
            }
        } else {
            for condition in &self.conditions {
                for (quarter, amount) in self.quarter.of_year().zip(condition.invoiced) {
                    add(&condition.id, quarter, amount);
                }
            }
        }
        let mut book = self.clone();
        for condition in &mut book.conditions {
            for (quarter, invoiced) in self.quarter.of_year().zip(&mut condition.invoiced) {
                let sum = sums.get(&(condition.id.as_str(), quarter)).copied();
                *invoiced = cents(sum.unwrap_or_default());
            }
        }
        book
    }

    /// Links that would settle an invoice of a condition with nothing due and
    /// the same amount of another condition of that supplier. Their notes are
    /// empty.
    pub fn split_suggestions(&self) -> Vec<SplitLink> {
        type Key<'a> = (&'a str, &'a str, Quarter);
        let year = |condition: &OutputCondition| {
            self.quarter
                .of_year()
                .zip(condition.due)
                .zip(condition.invoiced)
                .filter(|((quarter, _), _)| *quarter <= self.quarter)
        };
        let mut missing: HashMap<Key<'_>, Vec<(&str, Decimal)>> = HashMap::new();
        for condition in &self.conditions {
            for ((quarter, due), invoiced) in year(condition) {
                if let Some(due) = due.filter(|due| !cents(*due).is_zero() && invoiced.is_zero()) {
                    missing
                        .entry((&condition.supplier, &condition.currency, quarter))
                        .or_default()
                        .push((&condition.id, due));
                }
            }
        }
        let mut suggestions = Vec::new();
        for condition in &self.conditions {
            for ((quarter, due), invoiced) in year(condition) {
                if invoiced.is_zero() || due.is_none_or(|due| !cents(due).is_zero()) {
                    continue;
                }
                let key = (
                    condition.supplier.as_str(),
                    condition.currency.as_str(),
                    quarter,
                );
                let same = missing
                    .get(&key)
                    .into_iter()
                    .flatten()
                    .filter(|(_, due)| is_rounding(cents(*due) - invoiced));
                suggestions.extend(same.map(|(to, _)| SplitLink {
                    from: condition.id.clone(),
                    quarter,
                    to: (*to).to_owned(),
                    note: String::new(),
                }));
            }
        }
        suggestions
    }
}
