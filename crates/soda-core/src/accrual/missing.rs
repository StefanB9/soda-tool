//! Purchases that a supplier never reported.

use rust_decimal::Decimal;

use super::{Closing, bought};
use crate::{
    calculate::{Calculated, Invoicing, Terms, Unit},
    quarter::Quarter,
};

/// The latest quarters of a condition have no purchases, although some are
/// expected for the year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Missing {
    /// The first quarter without purchases.
    pub since: Quarter,
    /// What they are expected to earn under IFRS, in euros.
    pub amount: Decimal,
    /// False if the user said that nothing was bought.
    pub estimated: bool,
}

/// The conditions of a supplier with missing purchases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingReports {
    /// The supplier.
    pub supplier: String,
    /// The first quarter without purchases.
    pub since: Quarter,
    /// The number of conditions.
    pub conditions: usize,
    /// What they are expected to earn under IFRS, in euros.
    pub amount: Decimal,
    /// False if the user said that nothing was bought.
    pub estimated: bool,
}

/// The first of the empty quarters up to `quarter`. One with a figure of 0 is
/// known to be without purchases, and so is an empty one before others with
/// a figure.
fn since(terms: &Terms, quarter: Quarter) -> Option<Quarter> {
    let mut figures = terms.volumes.iter().zip(terms.entered);
    let last = figures.rposition(|(volume, entered)| entered || !volume.is_zero());
    let first = last.map_or(0, |last| last + 1);
    quarter
        .of_year()
        .nth(first)
        .filter(|since| *since <= quarter && terms.estimate > Decimal::ZERO)
}

/// The share of the year's expected purchases up to a quarter, with a quarter
/// of the year for each one that was never reported.
pub(super) fn expected_share(terms: &Terms, quarter: Quarter) -> Decimal {
    let known = bought(terms, quarter);
    let Some(since) = since(terms, quarter) else {
        return known;
    };
    let empty = Decimal::from(quarter.number() + 1 - since.number());
    let filled = known + empty / Decimal::from(4);
    filled.min(Decimal::ONE).max(known)
}

/// What a condition lacks up to a quarter, if its value depends on purchases.
pub(super) fn missing(year: &Calculated, quarter: Quarter) -> Option<Missing> {
    let terms = year.terms.as_ref()?;
    if terms.discount_in == Unit::Amount || matches!(terms.invoicing, Invoicing::OneOff(_)) {
        return None;
    }
    let share = expected_share(terms, quarter) - bought(terms, quarter);
    let amount = year.excel.value? * share;
    (!amount.is_zero()).then_some(Missing {
        since: since(terms, quarter)?,
        amount,
        estimated: true,
    })
}

impl Closing {
    /// The suppliers with missing purchases, the largest amounts first.
    pub fn missing(&self) -> Vec<MissingReports> {
        let mut found: Vec<MissingReports> = Vec::new();
        for line in &self.lines {
            let Some(missing) = line.missing else {
                continue;
            };
            if let Some(known) = found.iter_mut().find(|one| one.supplier == line.supplier) {
                known.since = known.since.min(missing.since);
                known.conditions += 1;
                known.amount += missing.amount;
            } else {
                found.push(MissingReports {
                    supplier: line.supplier.clone(),
                    since: missing.since,
                    conditions: 1,
                    amount: missing.amount,
                    estimated: missing.estimated,
                });
            }
        }
        found.sort_by(|a, b| b.amount.cmp(&a.amount).then(a.supplier.cmp(&b.supplier)));
        found
    }
}
