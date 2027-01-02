//! Which conditions share levels or a maximum: what the user recorded, and
//! what the workbook's formulas suggest.

mod offers;
mod read;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use rust_decimal::Decimal;
use soda_core::{Calculated, LevelGroup, Maximum, Total, Unit, YearRate};

pub(crate) use self::offers::Offer;
use super::CalculationList;

/// What conditions have in common.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Their combined purchases decide the level.
    Levels,
    /// They pay a maximum together.
    Maximum,
    /// Last year's purchases are converted with it.
    Rate,
}

/// An agreement as the user types it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Form {
    /// The conditions, with commas between them.
    pub(crate) conditions: String,
    /// The currency of the amounts.
    pub(crate) currency: String,
    /// The levels, with semicolons between them, or the maximum.
    pub(crate) amounts: String,
}

/// An agreement to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Agreed {
    /// Shared levels.
    Levels(LevelGroup),
    /// A maximum.
    Maximum(Maximum),
    /// Last year's exchange rate.
    Rate(YearRate),
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// What it is about.
    pub(crate) kind: Kind,
    /// Its number in the database; `None` if it is only suggested.
    pub(crate) id: Option<i64>,
    /// The supplier of its first condition.
    pub(crate) supplier: String,
    /// Its contents as text.
    pub(crate) form: Form,
    /// Excel's total of the conditions.
    pub(crate) total: Option<Total>,
}

impl CalculationList {
    /// The suggestions that are not recorded yet, then everything recorded.
    pub(crate) fn entries(&self) -> Vec<Entry> {
        let linked = &self.calculation.linked;
        let suggested = linked.iter().filter(|one| {
            let mut recorded = self.recorded.groups.iter();
            recorded.all(|(_, group)| group.members.is_disjoint(&one.group.members))
        });
        let suggested = suggested.map(|one| (None, &one.group));
        let recorded = self.recorded.groups.iter();
        let recorded = recorded.map(|(id, group)| (Some(*id), group));
        let levels = suggested.chain(recorded).map(|(id, group)| Entry {
            kind: Kind::Levels,
            id,
            supplier: self.supplier(&group.members),
            form: self.levels_form(group),
            total: linked
                .iter()
                .find(|one| !one.group.members.is_disjoint(&group.members))
                .and_then(|one| one.total.clone()),
        });
        let maximums = self.recorded.maximums.iter().map(|(id, maximum)| Entry {
            kind: Kind::Maximum,
            id: Some(*id),
            supplier: self.supplier(&maximum.members),
            form: maximum_form(maximum),
            total: None,
        });
        let year = self.last_year();
        let rates = self.recorded.rates.iter();
        let rates = rates.filter(|(_, rate)| rate.year == year);
        let rates = rates.map(|(id, rate)| {
            // Not grouped: rates are small, and every digit counts.
            let text = rate.rate.normalize().to_string();
            rate_entry(Some(*id), rate.currency.clone(), text)
        });
        let levels: Vec<Entry> = levels.collect();
        let missing: BTreeSet<String> = self
            .recorded
            .groups
            .iter()
            .map(|(_, group)| group)
            .chain(linked.iter().map(|one| &one.group))
            .flat_map(|group| self.missing_for(group))
            .collect();
        let missing = missing
            .into_iter()
            .map(|currency| rate_entry(None, currency, String::new()));
        missing.chain(levels).chain(maximums).chain(rates).collect()
    }

    /// The year before the workbook's.
    pub(crate) fn last_year(&self) -> u16 {
        self.quarter.year().saturating_sub(1)
    }

    /// The conditions with these names, on their own.
    fn members<'a>(
        &'a self,
        members: &'a BTreeSet<String>,
    ) -> impl Iterator<Item = &'a Calculated> {
        let conditions = self.calculation.conditions.iter();
        conditions.filter(|condition| members.contains(&condition.member()))
    }

    fn supplier(&self, members: &BTreeSet<String>) -> String {
        let first = self.members(members).next();
        first.map_or_else(String::new, |condition| condition.supplier.clone())
    }

    fn levels_form(&self, group: &LevelGroup) -> Form {
        Form {
            conditions: join(&group.members),
            currency: group.currency.clone(),
            amounts: self.levels_text(group),
        }
    }

    fn levels_text(&self, group: &LevelGroup) -> String {
        // Without the conditions only the size tells: no volume is that small.
        let is_small = |level: &Decimal| *level < Decimal::TEN;
        let growth = self.has_growth(&group.members)
            || self.members(&group.members).next().is_none() && group.levels.iter().all(is_small);
        let levels = group.levels.iter().map(|level| {
            if growth {
                format!("{}%", plain(*level * Decimal::ONE_HUNDRED))
            } else {
                plain(*level)
            }
        });
        levels.collect::<Vec<_>>().join("; ")
    }

    /// The currencies whose rate of last year decides about these levels but
    /// is not recorded.
    pub(crate) fn missing_rates(&self, agreed: &Agreed) -> Vec<String> {
        match agreed {
            Agreed::Levels(group) => self.missing_for(group),
            Agreed::Maximum(_) | Agreed::Rate(_) => Vec::new(),
        }
    }

    fn missing_for(&self, group: &LevelGroup) -> Vec<String> {
        let currencies = self.currencies(group);
        if currencies.len() < 2 || !self.has_growth(&group.members) {
            return Vec::new();
        }
        let year = self.last_year();
        let known = |currency: &str| {
            let mut rates = self.recorded.rates.iter();
            // A euro is always one euro.
            currency == "EUR"
                || rates.any(|(_, rate)| rate.year == year && rate.currency == currency)
        };
        let missing = currencies.into_iter().filter(|currency| !known(currency));
        missing.map(str::to_owned).collect()
    }

    /// The currencies of the levels and the conditions.
    fn currencies<'a>(&'a self, group: &'a LevelGroup) -> BTreeSet<&'a str> {
        let own = self.members(&group.members);
        own.map(|condition| condition.currency.as_str())
            .chain([group.currency.as_str()])
            .collect()
    }

    /// Whether levels of these conditions are growth on last year.
    fn has_growth(&self, members: &BTreeSet<String>) -> bool {
        self.members(members)
            .filter_map(|condition| condition.terms.as_ref())
            .any(|terms| terms.levels_in == Unit::Percent)
    }

    /// The conditions of an agreement as they would be with it, from top to
    /// bottom. `old` is the recorded one it replaces.
    pub(crate) fn preview(&self, agreed: &Agreed, old: Option<i64>) -> Vec<Calculated> {
        let mut recorded = self.recorded.clone();
        // The number of a new one is not used any further.
        let id = old.unwrap_or_default();
        let members = match agreed {
            Agreed::Levels(group) => {
                recorded.groups.retain(|(other, _)| Some(*other) != old);
                recorded.groups.push((id, group.clone()));
                group.members.clone()
            }
            Agreed::Maximum(maximum) => {
                recorded.maximums.retain(|(other, _)| Some(*other) != old);
                recorded.maximums.push((id, maximum.clone()));
                maximum.members.clone()
            }
            Agreed::Rate(rate) => {
                recorded.rates.retain(|(_, other)| {
                    (other.year, &other.currency) != (rate.year, &rate.currency)
                });
                recorded.rates.push((id, rate.clone()));
                let groups = recorded.groups.iter().map(|(_, group)| group);
                groups
                    .filter(|group| {
                        let currencies = self.currencies(group);
                        currencies.len() > 1
                            && currencies.contains(rate.currency.as_str())
                            && self.has_growth(&group.members)
                    })
                    .flat_map(|group| group.members.iter().cloned())
                    .collect()
            }
        };
        let mut conditions = self.calculation.with(&recorded.agreements());
        conditions.retain(|condition| members.contains(&condition.member()));
        conditions
    }
}

fn rate_entry(id: Option<i64>, currency: String, amounts: String) -> Entry {
    Entry {
        kind: Kind::Rate,
        id,
        supplier: String::new(),
        form: Form {
            conditions: String::new(),
            currency,
            amounts,
        },
        total: None,
    }
}

fn maximum_form(maximum: &Maximum) -> Form {
    Form {
        conditions: join(&maximum.members),
        currency: maximum.currency.clone(),
        amounts: plain(maximum.amount),
    }
}

fn join(members: &BTreeSet<String>) -> String {
    let members: Vec<&str> = members.iter().map(String::as_str).collect();
    members.join(", ")
}

/// A number with commas between the thousands, such as "1,234.5".
fn plain(number: Decimal) -> String {
    let text = number.normalize().to_string();
    let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
    let (sign, digits) = whole
        .strip_prefix('-')
        .map_or(("", whole), |digits| ("-", digits));
    let mut plain = sign.to_owned();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            plain.push(',');
        }
        plain.push(digit);
    }
    if !rest.is_empty() {
        plain.push('.');
        plain.push_str(rest);
        // Three digits would look like thousands.
        if rest.len() == 3 {
            plain.push('0');
        }
    }
    plain
}
