//! Entries that Excel calculates although they are probably typing mistakes.

use std::collections::{BTreeMap, HashMap};

use rust_decimal::Decimal;

use super::{
    Cause, Check, Finding, Place,
    conditions::{Columns, Condition, number},
    rules::{Findings, place},
};
use crate::layout::{Grid, text};

/// Discounts above it are looked at by the user: 5%.
const HIGH: Decimal = Decimal::from_parts(5, 0, 0, false, 2);

/// The discounts each condition is known to have, the latest last.
pub type KnownDiscounts = BTreeMap<String, Vec<Decimal>>;

/// The highest discount a condition can reach, such as 0.02 for 2%.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discount {
    /// The condition's number, or its name if it has none.
    pub condition: String,
    /// Its supplier.
    pub supplier: String,
    /// The discount.
    pub percent: Decimal,
    /// Where it is entered.
    pub place: Place,
}

/// The first levels that don't fit the level before them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Order {
    /// It starts lower.
    pub(super) lower_start: Option<usize>,
    /// It gives a lower discount.
    pub(super) lower_discount: Option<usize>,
    /// It starts at the same value.
    pub(super) same_start: Option<usize>,
}

/// Looks at the order of levels, each with its start and discount.
pub(super) fn order(levels: &[(Decimal, Decimal)]) -> Order {
    let first = |wrong: fn((Decimal, Decimal), (Decimal, Decimal)) -> bool| {
        let mut pairs = levels.iter().zip(levels.iter().skip(1));
        pairs
            .position(|(before, level)| wrong(*before, *level))
            .map(|at| at + 1)
    };
    Order {
        lower_start: first(|before, level| level.0 < before.0),
        lower_discount: first(|before, level| level.1 < before.1),
        same_start: first(|before, level| level.0 == before.0),
    }
}

/// A level in use, with its columns.
struct Level {
    columns: (u32, u32),
    values: (Decimal, Decimal),
}

/// Finds unusual entries of the conditions that count; returns their discounts.
pub(super) fn unusual<G: Grid>(
    grid: &G,
    conditions: &[Condition],
    columns: &Columns,
    findings: &mut Findings,
) -> Vec<Discount> {
    let active = || conditions.iter().filter(|condition| condition.active);
    same_numbers(active(), columns, findings);
    let mut discounts = Vec::with_capacity(conditions.len());
    for condition in active() {
        let value = |column| number(&grid.content(condition.row, column).value);
        let levels: Vec<Level> = columns
            .levels
            .iter()
            .filter_map(|&columns| {
                let values = (value(columns.0)?, value(columns.1)?);
                Some(Level { columns, values })
            })
            .collect();
        levels_in_order(condition, &levels, findings);
        // A discount counts even if its level has no start.
        let highest = columns
            .levels
            .iter()
            .filter_map(|&(_, column)| Some((value(column)?, column)))
            .max_by_key(|(percent, _)| *percent);
        if let Some((percent, column)) = highest
            && text(grid, condition.row, columns.discount_in) == "in %"
        {
            // Excel's own rounding is no change.
            let percent = percent.round_dp(6).normalize();
            discounts.push(Discount {
                condition: condition.member(),
                supplier: condition.supplier.clone(),
                percent,
                place: place(condition, column, percent_text(percent)),
            });
        }
    }
    discounts
}

fn percent_text(percent: Decimal) -> String {
    format!("{}%", (percent * Decimal::ONE_HUNDRED).normalize())
}

/// Finds numbers that several conditions have. Excel ignores their case.
fn same_numbers<'a>(
    active: impl Iterator<Item = &'a Condition>,
    columns: &Columns,
    findings: &mut Findings,
) {
    let mut by_number: BTreeMap<String, Vec<&Condition>> = BTreeMap::new();
    for condition in active.filter(|condition| !condition.id.is_empty()) {
        let same = by_number.entry(condition.id.to_lowercase()).or_default();
        same.push(condition);
    }
    for same in by_number.values().filter(|same| same.len() > 1) {
        let Some(first) = same.first() else {
            continue;
        };
        let mut names: HashMap<String, usize> = HashMap::with_capacity(same.len());
        for condition in same {
            let name = format!("{}: {}", condition.supplier, condition.description);
            // Another line with the same name is another member.
            let count = names.entry(name.clone()).or_default();
            *count += 1;
            findings.add(
                Cause::SameNumber {
                    condition: first.id.clone(),
                },
                format!("{name} ({count})"),
                place(condition, columns.id, condition.id.clone()),
                None,
            );
        }
    }
}

fn levels_in_order(condition: &Condition, levels: &[Level], findings: &mut Findings) {
    let values: Vec<_> = levels.iter().map(|level| level.values).collect();
    let found = order(&values);
    let supplier = || condition.supplier.clone();
    let starts = || {
        let starts: Vec<_> = values.iter().map(|(start, _)| start.normalize()).collect();
        format!("starts: {}", join(&starts))
    };
    let mut add = |cause, column, shows| {
        let place = place(condition, column, shows);
        findings.add(cause, condition.member(), place, None);
    };
    let level = |at: Option<usize>| levels.get(at?);
    if let Some(level) = level(found.lower_start) {
        let cause = Cause::LevelOrder {
            supplier: supplier(),
        };
        add(cause, level.columns.0, starts());
    }
    if let Some(level) = level(found.lower_discount) {
        let discounts: Vec<_> = values.iter().map(|(_, value)| value.normalize()).collect();
        let cause = Cause::LevelOrder {
            supplier: supplier(),
        };
        let shows = format!("discounts: {}", join(&discounts));
        add(cause, level.columns.1, shows);
    }
    if let Some(level) = level(found.same_start) {
        let cause = Cause::SameStart {
            supplier: supplier(),
        };
        add(cause, level.columns.0, starts());
    }
}

fn join(values: &[Decimal]) -> String {
    let texts: Vec<_> = values.iter().map(ToString::to_string).collect();
    texts.join(", ")
}

impl Check {
    /// Adds a finding for each high discount that is new or has changed;
    /// `known` has what the user has seen before. Returns what is known from
    /// now on. Without anything known, this copy is the start.
    pub fn compare_discounts(&mut self, known: &KnownDiscounts) -> Vec<(String, Decimal)> {
        let mut remember = Vec::new();
        for discount in &self.discounts {
            let before = known.get(&discount.condition);
            let percent = discount.percent;
            let latest = before.and_then(|before| before.last().copied());
            if latest == Some(percent) {
                continue;
            }
            let seen = before.is_some_and(|before| before.contains(&percent));
            if known.is_empty() || seen || percent <= HIGH {
                remember.push((discount.condition.clone(), percent));
                continue;
            }
            self.findings.push(Finding {
                cause: Cause::HighDiscount {
                    condition: discount.condition.clone(),
                    supplier: discount.supplier.clone(),
                    percent,
                    before: latest,
                },
                members: [discount.condition.clone()].into(),
                places: vec![discount.place.clone()],
                effect: None,
            });
        }
        remember
    }
}
