//! Which conditions share levels or a maximum: what the user recorded, and
//! what the workbook's formulas suggest.

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use rust_decimal::Decimal;
use soda_core::{Calculated, LevelGroup, Maximum, Total, Unit};

use super::CalculationList;

/// What conditions have in common.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Their combined purchases decide the level.
    Levels,
    /// They pay a maximum together.
    Maximum,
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
            form: Form {
                conditions: join(&group.members),
                currency: group.currency.clone(),
                amounts: self.levels_text(group),
            },
            total: linked
                .iter()
                .find(|one| !one.group.members.is_disjoint(&group.members))
                .and_then(|one| one.total.clone()),
        });
        let maximums = self.recorded.maximums.iter().map(|(id, maximum)| Entry {
            kind: Kind::Maximum,
            id: Some(*id),
            supplier: self.supplier(&maximum.members),
            form: Form {
                conditions: join(&maximum.members),
                currency: maximum.currency.clone(),
                amounts: plain(maximum.amount),
            },
            total: None,
        });
        levels.chain(maximums).collect()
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

    fn levels_text(&self, group: &LevelGroup) -> String {
        let growth = self
            .members(&group.members)
            .filter_map(|condition| condition.terms.as_ref())
            .any(|terms| terms.levels_in == Unit::Percent);
        let levels = group.levels.iter().map(|level| {
            if growth {
                format!("{}%", plain(*level * Decimal::ONE_HUNDRED))
            } else {
                plain(*level)
            }
        });
        levels.collect::<Vec<_>>().join("; ")
    }

    /// Reads what the user typed, or says what is wrong with it.
    pub(crate) fn read(&self, kind: Kind, form: &Form) -> Result<Agreed, String> {
        let members: BTreeSet<String> = parts(&form.conditions, ',').map(str::to_owned).collect();
        for member in &members {
            let mut conditions = self.calculation.conditions.iter();
            if conditions.all(|condition| condition.member() != *member) {
                return Err(format!(
                    "\"{member}\" is not among the conditions that count in this workbook."
                ));
            }
        }
        if members.is_empty() {
            return Err("Name at least one condition.".to_owned());
        }
        let currency = form.currency.trim().to_uppercase();
        if !self.calculation.rates.contains_key(&currency) {
            return Err(format!("\"Info\" has no exchange rate for \"{currency}\"."));
        }
        match kind {
            Kind::Levels => {
                let levels = self.read_levels(&members, &form.amounts)?;
                Ok(Agreed::Levels(LevelGroup {
                    members,
                    currency,
                    levels,
                }))
            }
            Kind::Maximum => {
                let amount = Some(form.amounts.trim())
                    .filter(|text| !text.is_empty())
                    .ok_or("Enter the maximum.")?;
                let amount = read_number(amount)?;
                if amount <= Decimal::ZERO {
                    return Err("The maximum must be more than 0.".to_owned());
                }
                Ok(Agreed::Maximum(Maximum {
                    members,
                    currency,
                    amount,
                }))
            }
        }
    }

    fn read_levels(&self, members: &BTreeSet<String>, text: &str) -> Result<Vec<Decimal>, String> {
        if members.len() < 2 {
            return Err("Name at least two conditions that share their levels.".to_owned());
        }
        let terms = || {
            let members = self.members(members);
            members.filter_map(|condition| Some((condition, condition.terms.as_ref()?)))
        };
        let growth = terms().any(|(_, terms)| terms.levels_in == Unit::Percent);
        if growth && terms().any(|(_, terms)| terms.levels_in == Unit::Amount) {
            return Err(
                "Some of these conditions have levels in growth and some in amounts, so they \
                 cannot share them."
                    .to_owned(),
            );
        }
        let levels = parts(text, ';')
            .map(|text| match (text.strip_suffix('%'), growth) {
                (Some(share), true) => Ok(read_share(share.trim_end())? / Decimal::ONE_HUNDRED),
                (None, false) => read_number(text),
                (None, true) => Err(format!(
                    "The levels are growth, so write \"{text}\" with a % sign."
                )),
                (Some(_), false) => Err(format!(
                    "The levels are amounts, so write \"{text}\" without a % sign."
                )),
            })
            .collect::<Result<Vec<_>, String>>()?;
        if levels.is_empty() {
            return Err("Enter where each level starts.".to_owned());
        }
        if levels.windows(2).any(|pair| pair.first() >= pair.last()) {
            return Err("Write the levels in order, the lowest first.".to_owned());
        }
        for (condition, terms) in terms() {
            if terms.levels.len() != levels.len() {
                return Err(format!(
                    "{} has {} levels in the workbook, but you entered {}.",
                    condition.member(),
                    terms.levels.len(),
                    levels.len()
                ));
            }
        }
        Ok(levels)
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
                &group.members
            }
            Agreed::Maximum(maximum) => {
                recorded.maximums.retain(|(other, _)| Some(*other) != old);
                recorded.maximums.push((id, maximum.clone()));
                &maximum.members
            }
        };
        let mut conditions = self.calculation.with(&recorded.agreements());
        conditions.retain(|condition| members.contains(&condition.member()));
        conditions
    }
}

fn join(members: &BTreeSet<String>) -> String {
    let members: Vec<&str> = members.iter().map(String::as_str).collect();
    members.join(", ")
}

/// The parts of a text that are not empty.
fn parts(text: &str, separator: char) -> impl Iterator<Item = &str> {
    let parts = text.split(separator).map(str::trim);
    parts.filter(|part| !part.is_empty())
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

/// Reads an amount. "2.000" and "2,5" are refused: they mean something else
/// in German than in English.
fn read_number(text: &str) -> Result<Decimal, String> {
    let (whole, rest) = text.split_once('.').unwrap_or((text, ""));
    if rest.len() == 3 && !whole.trim_start_matches(['-', '0']).is_empty() {
        return Err(unclear(text));
    }
    read_share(text)
}

fn read_share(text: &str) -> Result<Decimal, String> {
    let (whole, rest) = text.split_once('.').unwrap_or((text, ""));
    let mut groups = whole.trim_start_matches('-').split(',');
    let first = groups.next().unwrap_or_default();
    let grouped = whole.contains(',');
    let clear = (!grouped || (1..=3).contains(&first.len()))
        && groups.all(|group| group.len() == 3)
        && rest.bytes().all(|byte| byte.is_ascii_digit());
    text.replace(',', "")
        .parse()
        .ok()
        .filter(|_| clear)
        .ok_or_else(|| unclear(text))
}

fn unclear(text: &str) -> String {
    format!("\"{text}\" is not clear. Write amounts like 2,000 or 2000.50.")
}
