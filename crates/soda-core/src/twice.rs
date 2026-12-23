//! Finds sales that would count twice.

use std::collections::{BTreeMap, BTreeSet};

use crate::{query::QueryResult, row::AutoshipRow, rule::Rule};

/// The rows, by position, that take sales another row takes as well, whatever
/// the price basis. Rows that split one total are fine.
pub fn counted_twice(rows: &[(&AutoshipRow, Option<&Rule>)], query: &QueryResult) -> Vec<usize> {
    let mut takers: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (index, (row, rule)) in rows.iter().enumerate() {
        let Some(rule) = rule.filter(|_| !row.is_split()) else {
            continue;
        };
        for pair in query.pairs_of(&rule.key) {
            takers.entry(pair).or_default().push(index);
        }
    }
    let twice: BTreeSet<usize> = takers
        .into_values()
        .filter(|rows| rows.len() > 1)
        .flatten()
        .collect();
    twice.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;
    use crate::{
        amount::AmountFormula,
        query::test_support::query,
        row::{Figure, RowKey},
        rule::{MatchKey, PriceBasis},
    };

    fn row(split: bool) -> Result<AutoshipRow> {
        let mut figures = [const { Figure::Empty }; 4];
        if split {
            figures[0] = Figure::Amount(AmountFormula::parse("5*(A1)").context("a split")?);
        }
        Ok(AutoshipRow {
            row: 7,
            key: RowKey {
                supplier_id: "1".to_owned(),
                description: "Autoship".to_owned(),
            },
            supplier: "Acme".to_owned(),
            currency: "EUR".to_owned(),
            figures,
        })
    }

    /// Checks rules written as "manufacturer/supplier"; either may be "*",
    /// and "" is a row without a rule.
    fn check(rules: &[&str], split: bool) -> Result<Vec<usize>> {
        let query = query(&["A,A,1,1,1,1", "A,X,1,1,1,1", "B,X,1,1,1,1", "C,C,1,1,1,1"])?;
        let row = row(split)?;
        let rules: Vec<Option<Rule>> = rules
            .iter()
            .map(|rule| {
                let key = match rule.split_once('/')? {
                    (name, "*") => MatchKey::Manufacturer(name.to_owned()),
                    ("*", name) => MatchKey::Supplier(name.to_owned()),
                    (manufacturer, supplier) => MatchKey::Both {
                        manufacturer: manufacturer.to_owned(),
                        supplier: supplier.to_owned(),
                    },
                };
                Some(Rule {
                    key,
                    basis: PriceBasis::Sales,
                })
            })
            .collect();
        let rows: Vec<_> = rules.iter().map(|rule| (&row, rule.as_ref())).collect();
        Ok(counted_twice(&rows, &query))
    }

    #[test]
    fn test_counted_twice_finds_rules_with_common_sales() -> Result<()> {
        assert_eq!(check(&["A/*", "C/*", "", "a/*"], false)?, [0, 3]);
        assert_eq!(check(&["A/*", "*/A"], false)?, [0, 1]);
        assert_eq!(check(&["A/X", "*/X", "C/*"], false)?, [0, 1]);
        Ok(())
    }

    #[test]
    fn test_counted_twice_accepts_separate_sales_and_split_totals() -> Result<()> {
        assert_eq!(check(&["A/X", "B/X", "*/A", "C/*"], false)?, []);
        assert_eq!(check(&["A/*", "A/*"], true)?, []);
        assert_eq!(check(&["Z/*", "Z/*"], false)?, [], "not in the query");
        Ok(())
    }
}
