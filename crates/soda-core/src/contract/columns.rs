//! The columns of a contract's table that a value counts for.

use std::collections::{BTreeMap, BTreeSet};

use super::{Contract, ContractTerm, Offer};

/// The columns that the user chose for values, by the values' keys.
pub type ColumnChoices = BTreeMap<String, BTreeSet<String>>;

/// A column of values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractColumn {
    /// What it is called; no other column of the table is called the same.
    pub(super) label: String,
    /// The products or countries it is for; `None` for all.
    pub(super) range: Option<String>,
    pub(super) currency: String,
}

/// The columns that a condition's value counts for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermColumns {
    /// The lasting identity of the value in its contract. Conditions for
    /// several columns with the same value share it.
    pub key: String,
    /// The names of the columns.
    pub labels: BTreeSet<String>,
    /// The print does not clearly say which columns it is for.
    pub unsure: bool,
}

/// Gives every column a name of its own.
pub(super) fn named(columns: Vec<(Option<String>, String)>) -> Vec<ContractColumn> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let columns = columns.into_iter();
    columns
        .map(|(range, currency)| {
            let name = range.as_deref().unwrap_or("All");
            let count = seen.entry(name.to_owned()).or_default();
            *count += 1;
            let label = match count {
                1 => name.to_owned(),
                count => format!("{name} ({count})"),
            };
            ContractColumn {
                label,
                range,
                currency,
            }
        })
        .collect()
}

/// The conditions for a value, like `term`: one if it is for the whole table,
/// else one for each of its columns. A row of the workbook has one currency,
/// so each currency has a condition of its own.
pub(super) fn split(term: &ContractTerm, columns: &[ContractColumn]) -> Vec<ContractTerm> {
    let own = columns.iter();
    let own: Vec<_> = own
        .filter(|column| term.columns.labels.contains(&column.label))
        .collect();
    let is_whole = own.len() == columns.len();
    let mut parts: Vec<(&str, Option<String>)> = Vec::new();
    for column in &own {
        let currency = column.currency.as_str();
        let mut same = own.iter().filter(|other| other.currency == currency);
        if same.clone().any(|other| other.range.is_none()) {
            // The others are part of it.
            if !parts.contains(&(currency, None)) {
                parts.push((currency, None));
            }
        } else if !is_whole {
            parts.push((currency, column.range.clone()));
        } else if !parts.iter().any(|(own, _)| *own == currency) {
            let is_only = same.clone().count() == columns.len();
            let ranges: Vec<&str> = same
                .by_ref()
                .filter_map(|one| one.range.as_deref())
                .collect();
            parts.push((currency, (!is_only).then(|| ranges.join(", "))));
        }
    }
    // The same amount in two currencies is unlikely.
    let mut currencies = parts.iter().map(|(currency, _)| *currency);
    let first = currencies.next();
    let is_twice =
        matches!(term.offer, Offer::Amount(_)) && currencies.any(|own| Some(own) != first);
    let parts = parts.into_iter();
    parts
        .map(|(currency, range)| {
            let mut part = term.clone();
            currency.clone_into(&mut part.currency);
            part.range = range;
            part.columns.unsure |= is_twice;
            part
        })
        .collect()
}

impl Contract {
    /// The names of the columns with values, from left to right. A
    /// supplementary agreement has none.
    pub fn columns(&self) -> Vec<&str> {
        self.columns.iter().map(|own| own.label.as_str()).collect()
    }

    /// The contract with the columns that the user chose for some values.
    /// Choices without a column of the contract change nothing.
    #[must_use]
    pub fn with_columns(&self, choices: &ColumnChoices) -> Self {
        let mut done: BTreeSet<&str> = BTreeSet::new();
        let mut terms = Vec::with_capacity(self.terms.len());
        for term in &self.terms {
            let key = term.columns.key.as_str();
            let chosen = choices.get(key).map(|chosen| {
                let labels = self.columns.iter().map(|column| &column.label);
                labels
                    .filter(|label| chosen.contains(*label))
                    .cloned()
                    .collect::<BTreeSet<String>>()
            });
            let Some(labels) = chosen.filter(|chosen| !chosen.is_empty()) else {
                terms.push(term.clone());
                continue;
            };
            if done.insert(key) {
                let mut own = term.clone();
                own.columns.labels = labels;
                own.columns.unsure = false;
                let parts = split(&own, &self.columns).into_iter();
                terms.extend(parts.map(|mut part| {
                    // The user has decided.
                    part.columns.unsure = false;
                    part
                }));
            }
        }
        Self {
            terms,
            ..self.clone()
        }
    }
}
