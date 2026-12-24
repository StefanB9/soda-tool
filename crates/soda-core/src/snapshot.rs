//! The key figures of a workbook copy, and how two copies differ.

#[cfg(test)]
mod tests;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use rust_decimal::Decimal;

use crate::{quarter::Quarter, same_amount};

/// A condition's key figures.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConditionFigures {
    /// Its supplier.
    pub supplier: String,
    /// Its description.
    pub description: String,
    /// The agreement's status, such as "certain, not considered".
    pub status: String,
    /// The discount reached, such as 0.02 for 2%.
    pub percent: Option<Decimal>,
    /// The base in its currency.
    pub base: Option<Decimal>,
    /// The value for the year in euros.
    pub value: Option<Decimal>,
}

/// A row with figures entered by hand.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FigureName {
    /// Its supplier.
    pub supplier: String,
    /// Its description.
    pub description: String,
}

/// The key figures of a workbook copy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// The quarter the copy is set to.
    pub quarter: Option<Quarter>,
    /// The conditions by their number.
    pub conditions: BTreeMap<String, ConditionFigures>,
    /// The figures of the four quarters.
    pub figures: BTreeMap<FigureName, [Option<Decimal>; 4]>,
}

/// What changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Field {
    /// The agreement's status.
    Status,
    /// The discount reached.
    Percent,
    /// The base.
    Base,
    /// The value for the year.
    Value,
    /// The figure of a quarter, 1 to 4.
    Quarter(u8),
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status => f.write_str("Status"),
            Self::Percent => f.write_str("Reached %"),
            Self::Base => f.write_str("Base"),
            Self::Value => f.write_str("Value in €"),
            Self::Quarter(number) => write!(f, "Q{number}"),
        }
    }
}

/// A field's text or number before or after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// A text.
    Text(String),
    /// A share, such as 0.02.
    Share(Option<Decimal>),
    /// An amount.
    Amount(Option<Decimal>),
}

/// Whether something was there before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChangeKind {
    /// Only in the new copy.
    Added,
    /// Only in the old copy.
    Removed,
    /// In both, with other figures.
    Changed,
}

/// What a change is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    /// A condition, by its number.
    Condition(String),
    /// A row with figures.
    Figures,
}

/// A difference between two copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// Whether it was there before.
    pub kind: ChangeKind,
    /// What it is about.
    pub subject: Subject,
    /// The supplier.
    pub supplier: String,
    /// The description.
    pub description: String,
    /// The changed fields, before and after.
    pub fields: Vec<(Field, Shown, Shown)>,
    /// The change of the condition's value in euros.
    pub effect: Option<Decimal>,
    /// True if a figure of a quarter before the new copy's changed.
    pub earlier_quarter: bool,
}

/// Collects entries by name. Twins get a number of their own, so that none is
/// lost.
pub(crate) fn unique<K: Ord, V>(
    entries: impl Iterator<Item = (K, V)>,
    numbered: impl Fn(&K, usize) -> K,
) -> BTreeMap<K, V> {
    let mut found = BTreeMap::new();
    for (name, value) in entries {
        let mut free = None;
        let mut number = 1;
        while found.contains_key(free.as_ref().unwrap_or(&name)) {
            number += 1;
            free = Some(numbered(&name, number));
        }
        found.insert(free.unwrap_or(name), value);
    }
    found
}

impl Snapshot {
    /// What is different in this copy than in `old`: conditions by their
    /// effect, then rows with figures, those of earlier quarters first.
    pub fn since(&self, old: &Self) -> Vec<Difference> {
        let ids: BTreeSet<&String> = self
            .conditions
            .keys()
            .chain(old.conditions.keys())
            .collect();
        let mut conditions: Vec<Difference> = ids
            .into_iter()
            .filter_map(|id| condition(id, old.conditions.get(id), self.conditions.get(id)))
            .collect();
        conditions.sort_by_key(|difference| Reverse(difference.effect.map(|effect| effect.abs())));
        let names: BTreeSet<&FigureName> = self.figures.keys().chain(old.figures.keys()).collect();
        let mut figures: Vec<Difference> = names
            .into_iter()
            .filter_map(|name| {
                let current = self.quarter.map_or(1, Quarter::number);
                figures(name, old.figures.get(name), self.figures.get(name), current)
            })
            .collect();
        figures.sort_by_key(|difference| !difference.earlier_quarter);
        conditions.append(&mut figures);
        conditions
    }
}

/// Whether something was added, removed or may have changed, and the figures
/// that describe it; `None` if it is in neither copy.
fn kind<'a, T>(old: Option<&'a T>, new: Option<&'a T>) -> Option<(ChangeKind, &'a T)> {
    match (old, new) {
        (None, None) => None,
        (None, Some(new)) => Some((ChangeKind::Added, new)),
        (Some(old), None) => Some((ChangeKind::Removed, old)),
        (Some(_), Some(new)) => Some((ChangeKind::Changed, new)),
    }
}

fn condition(
    id: &str,
    old: Option<&ConditionFigures>,
    new: Option<&ConditionFigures>,
) -> Option<Difference> {
    let (kind, about) = kind(old, new)?;
    let nothing = ConditionFigures::default();
    let (before, after) = (old.unwrap_or(&nothing), new.unwrap_or(&nothing));
    let mut fields = Vec::new();
    if before.status != after.status {
        let text = |figures: &ConditionFigures| Shown::Text(figures.status.clone());
        fields.push((Field::Status, text(before), text(after)));
    }
    let percents = [before, after].map(|figures| figures.percent.unwrap_or_default());
    // Excel's results differ in the last digits.
    if (percents[0] - percents[1]).abs() > Decimal::new(1, 6) {
        let (before, after) = (before.percent, after.percent);
        fields.push((Field::Percent, Shown::Share(before), Shown::Share(after)));
    }
    amounts(&mut fields, Field::Base, before.base, after.base);
    amounts(&mut fields, Field::Value, before.value, after.value);
    if kind == ChangeKind::Changed && fields.is_empty() {
        return None;
    }
    let effect = (before.value.is_some() || after.value.is_some())
        .then(|| after.value.unwrap_or_default() - before.value.unwrap_or_default());
    Some(Difference {
        kind,
        subject: Subject::Condition(id.to_owned()),
        supplier: about.supplier.clone(),
        description: about.description.clone(),
        fields,
        effect,
        earlier_quarter: false,
    })
}

fn figures(
    name: &FigureName,
    old: Option<&[Option<Decimal>; 4]>,
    new: Option<&[Option<Decimal>; 4]>,
    current: u8,
) -> Option<Difference> {
    let (kind, _) = kind(old, new)?;
    let mut fields = Vec::new();
    let before = old.copied().unwrap_or_default();
    let after = new.copied().unwrap_or_default();
    for (quarter, (before, after)) in (1..).zip(before.into_iter().zip(after)) {
        amounts(&mut fields, Field::Quarter(quarter), before, after);
    }
    if kind == ChangeKind::Changed && fields.is_empty() {
        return None;
    }
    let earlier_quarter = fields
        .iter()
        .any(|(field, ..)| matches!(field, Field::Quarter(quarter) if *quarter < current));
    Some(Difference {
        kind,
        subject: Subject::Figures,
        supplier: name.supplier.clone(),
        description: name.description.clone(),
        fields,
        effect: None,
        earlier_quarter,
    })
}

/// Adds an amount's field if it is more than rounding.
fn amounts(
    fields: &mut Vec<(Field, Shown, Shown)>,
    field: Field,
    before: Option<Decimal>,
    after: Option<Decimal>,
) {
    if !same_amount(before.unwrap_or_default(), after.unwrap_or_default()) {
        fields.push((field, Shown::Amount(before), Shown::Amount(after)));
    }
}
