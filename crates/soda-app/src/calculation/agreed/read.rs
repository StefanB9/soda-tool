//! Reads an agreement as the user types it.

use std::collections::BTreeSet;

use rust_decimal::Decimal;
use soda_core::{LevelGroup, Maximum, Unit, YearRate};

use super::{Agreed, CalculationList, Form, Kind};

impl CalculationList {
    /// Reads what the user typed, or says what is wrong with it.
    pub(crate) fn read(&self, kind: Kind, form: &Form) -> Result<Agreed, String> {
        if kind == Kind::Rate {
            return self.read_rate(form);
        }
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
            Kind::Maximum | Kind::Rate => {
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

    fn read_rate(&self, form: &Form) -> Result<Agreed, String> {
        let text = form.amounts.trim();
        // A comma could mean decimals or thousands.
        let rate = Some(text)
            .filter(|text| !text.contains(','))
            .and_then(|text| text.parse().ok())
            .filter(|rate| *rate > Decimal::ZERO)
            .ok_or("Enter the rate as units per euro, such as 1.23456.")?;
        Ok(Agreed::Rate(YearRate {
            year: self.last_year(),
            currency: form.currency.clone(),
            rate,
        }))
    }
}

/// The parts of a text that are not empty.
fn parts(text: &str, separator: char) -> impl Iterator<Item = &str> {
    let parts = text.split(separator).map(str::trim);
    parts.filter(|part| !part.is_empty())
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
