//! What the user recorded about conditions that belong together.

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use rust_decimal::Decimal;

use super::{Calculated, Calculation, Combined, Problem, Results, Taken, results};

/// Conditions that share their levels: their combined purchases decide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelGroup {
    /// The conditions, as [`Calculated::member`] names them.
    pub members: BTreeSet<String>,
    /// The currency of the levels.
    pub currency: String,
    /// Where the levels start, the lowest first: volumes or growth.
    pub levels: Vec<Decimal>,
}

/// The most that one or several conditions pay together in a year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Maximum {
    /// The conditions, as [`Calculated::member`] names them.
    pub members: BTreeSet<String>,
    /// The currency of the amount.
    pub currency: String,
    /// The amount.
    pub amount: Decimal,
}

/// The exchange rate of an earlier year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearRate {
    /// The year.
    pub year: u16,
    /// The currency.
    pub currency: String,
    /// Units of the currency per euro.
    pub rate: Decimal,
}

/// Everything the user recorded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Agreements {
    /// Conditions with shared levels.
    pub groups: Vec<LevelGroup>,
    /// Maximum amounts.
    pub maximums: Vec<Maximum>,
    /// Rates to convert last year's purchases with.
    pub rates: Vec<YearRate>,
}

impl Calculation {
    /// The conditions with shared levels and maximums applied.
    pub fn with(&self, agreements: &Agreements) -> Vec<Calculated> {
        let mut conditions = self.conditions.clone();
        for group in &agreements.groups {
            let shared = self
                .partners(
                    &conditions,
                    &group.members,
                    &group.currency,
                    &agreements.rates,
                )
                .and_then(|partners| share(&mut conditions, group, partners));
            refuse(&mut conditions, &group.members, shared);
        }
        for maximum in &agreements.maximums {
            let capped = self
                .partners(&conditions, &maximum.members, &maximum.currency, &[])
                .map(|partners| cap(&mut conditions, maximum.amount, &partners));
            refuse(&mut conditions, &maximum.members, capped);
        }
        conditions
    }

    /// The recorded rate of the year before the workbook's.
    fn last_year_rate(&self, currency: &str, rates: &[YearRate]) -> Option<Decimal> {
        let last_year = self.quarter?.year().checked_sub(1)?;
        rates
            .iter()
            .find(|rate| rate.year == last_year && rate.currency == currency)
            .map(|rate| rate.rate)
    }

    /// Finds conditions that belong together, from top to bottom.
    fn partners(
        &self,
        conditions: &[Calculated],
        members: &BTreeSet<String>,
        currency: &str,
        rates: &[YearRate],
    ) -> Result<Vec<Partner>, Problem> {
        let rate = self
            .rates
            .get(currency)
            .ok_or_else(|| Problem::NoRate(currency.to_owned()))?;
        let last_rate = self.last_year_rate(currency, rates).unwrap_or(*rate);
        let mut partners = Vec::with_capacity(members.len());
        for member in members {
            let partner = conditions
                .iter()
                .enumerate()
                .find_map(|(index, condition)| {
                    let own = condition.rate.filter(|_| condition.app.is_ok())?;
                    (condition.member() == *member).then_some(())?;
                    let factor = rate.checked_div(own)?;
                    let last_own = self
                        .last_year_rate(&condition.currency, rates)
                        .unwrap_or(own);
                    Some(Partner {
                        index,
                        own,
                        factor,
                        last_factor: last_rate.checked_div(last_own)?,
                    })
                });
            partners.push(partner.ok_or_else(|| Problem::Partner(member.clone()))?);
        }
        partners.sort_by_key(|partner| partner.index);
        Ok(partners)
    }
}

/// A condition that belongs together with others.
struct Partner {
    index: usize,
    /// Units of its currency per euro.
    own: Decimal,
    /// Units of the common currency per unit of its own.
    factor: Decimal,
    /// The same for last year's purchases.
    last_factor: Decimal,
}

/// Nothing is calculated for conditions whose partners are not clear: a
/// wrong amount would look right.
fn refuse(conditions: &mut [Calculated], members: &BTreeSet<String>, done: Result<(), Problem>) {
    if let Err(problem) = done {
        for condition in conditions {
            if condition.app.is_ok() && members.contains(&condition.member()) {
                condition.app = Err(problem.clone());
            }
        }
    }
}

/// Calculates conditions again with their combined volume.
fn share(
    conditions: &mut [Calculated],
    group: &LevelGroup,
    partners: Vec<Partner>,
) -> Result<(), Problem> {
    let mut combined = Combined {
        volume: Decimal::ZERO,
        last_year: Decimal::ZERO,
    };
    for partner in &partners {
        let terms = conditions
            .get(partner.index)
            .and_then(|condition| condition.terms.as_ref());
        if let Some(terms) = terms {
            if terms.levels.len() != group.levels.len() {
                return Err(Problem::LevelCount);
            }
            combined.volume += terms.worth().base * partner.factor;
            combined.last_year += terms.agreed.unwrap_or(terms.last_year) * partner.last_factor;
        }
    }
    for partner in partners {
        let Some(condition) = conditions.get_mut(partner.index) else {
            continue;
        };
        if let Some(terms) = &mut condition.terms {
            for (level, from) in terms.levels.iter_mut().zip(&group.levels) {
                level.from = *from;
            }
            terms.combined = Some(combined);
            condition.app = Ok(results(terms, partner.own));
            condition.taken.remove(&Taken::Levels);
        }
    }
    Ok(())
}

/// Lowers what is more than a maximum. The year is used up from top to
/// bottom, the amounts to be invoiced quarter by quarter.
fn cap(conditions: &mut [Calculated], maximum: Decimal, partners: &[Partner]) {
    let mut left = maximum;
    for partner in partners {
        let Some(condition) = conditions.get_mut(partner.index) else {
            continue;
        };
        if let Ok(Results {
            value: Some(value), ..
        }) = &mut condition.app
        {
            condition.capped |= take(value, partner.own * partner.factor, &mut left);
        }
    }
    let mut left = maximum;
    for quarter in 0..4 {
        for partner in partners {
            let Some(condition) = conditions.get_mut(partner.index) else {
                continue;
            };
            let amount = condition
                .app
                .as_mut()
                .ok()
                .and_then(|app| app.quarters.get_mut(quarter));
            if let Some(Some(amount)) = amount {
                condition.capped |= take(amount, partner.factor, &mut left);
            }
        }
    }
}

/// Takes an amount from what is left, or lowers it to that. `factor` is what
/// one unit of the amount is in the currency of `left`.
fn take(amount: &mut Decimal, factor: Decimal, left: &mut Decimal) -> bool {
    let wanted = *amount * factor;
    // The last digits of a conversion are no excess.
    if wanted <= *left + Decimal::new(1, 6) {
        *left = (*left - wanted.max(Decimal::ZERO)).max(Decimal::ZERO);
        return false;
    }
    *amount = left.checked_div(factor).unwrap_or_default();
    *left = Decimal::ZERO;
    true
}
