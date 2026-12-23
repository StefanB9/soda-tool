//! Suggests rules for a row from its names and the figures already there.

use std::{cmp::Reverse, collections::BTreeSet};

use rust_decimal::Decimal;

use crate::{
    quarter::Quarter,
    query::QueryResult,
    row::AutoshipRow,
    rule::{MatchKey, PriceBasis, Rule},
    same_amount,
};

/// How a name in the query relates to the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NameMatch {
    /// Not at all.
    None,
    /// The row's description mentions it.
    Mentioned,
    /// It starts like the row's supplier.
    Similar,
    /// It is the row's supplier.
    Equal,
}

/// What speaks for a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Evidence {
    /// The quarters whose figure is the query's to the cent.
    pub exact: usize,
    /// The quarters whose figure is within 3 % of the query's.
    pub close: usize,
    /// The names.
    pub name: NameMatch,
}

/// A rule the user can confirm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// The rule.
    pub rule: Rule,
    /// What speaks for it.
    pub evidence: Evidence,
}

/// Rules that could fit `row` in `year`, the most likely first.
pub fn suggest(row: &AutoshipRow, query: &QueryResult, year: u16) -> Vec<Suggestion> {
    let bases = PriceBasis::from_description(&row.key.description)
        .map_or_else(|| PriceBasis::ALL.to_vec(), |basis| vec![basis]);
    let figures: Vec<(Quarter, Decimal)> = (1..=4)
        .filter_map(|number| Quarter::new(year, number))
        .filter_map(|quarter| Some((quarter, row.figure(quarter).amount()?)))
        .filter(|(_, amount)| !amount.is_zero())
        .collect();
    let mut found: Vec<Suggestion> = candidates(query)
        .into_iter()
        .flat_map(|key| bases.iter().map(move |&basis| (key.clone(), basis)))
        .map(|(key, basis)| {
            let name = match &key {
                MatchKey::Manufacturer(name)
                | MatchKey::Supplier(name)
                | MatchKey::Both { supplier: name, .. } => name_match(row, name),
            };
            let rule = Rule { key, basis };
            let mut evidence = Evidence {
                exact: 0,
                close: 0,
                name,
            };
            for &(quarter, amount) in &figures {
                let Some(total) = query.total(&rule, quarter) else {
                    continue;
                };
                evidence.exact += usize::from(same_amount(amount, total));
                // 3 % of the amount, without a division.
                let is_close = (amount - total).abs() * Decimal::ONE_HUNDRED
                    <= amount.abs() * Decimal::from(3);
                evidence.close += usize::from(is_close);
            }
            Suggestion { rule, evidence }
        })
        .filter(|found| found.evidence.exact > 0 || found.evidence.name != NameMatch::None)
        .collect();
    // A stable sort: equal ones keep the order of the candidates.
    found.sort_by_key(|found| {
        let Evidence { exact, close, name } = found.evidence;
        Reverse((exact, name, close))
    });
    found
}

/// Every rule key the query allows: manufacturers, then suppliers, then the
/// pairs that neither covers alone.
fn candidates(query: &QueryResult) -> Vec<MatchKey> {
    let pairs = query.pairs();
    let manufacturers: BTreeSet<&str> = pairs.iter().map(|(name, _)| *name).collect();
    let suppliers: BTreeSet<&str> = pairs.iter().map(|(_, name)| *name).collect();
    let mut keys = Vec::with_capacity(manufacturers.len() + suppliers.len() + pairs.len());
    keys.extend(
        manufacturers
            .into_iter()
            .map(|name| MatchKey::Manufacturer(name.to_owned())),
    );
    keys.extend(
        suppliers
            .into_iter()
            .map(|name| MatchKey::Supplier(name.to_owned())),
    );
    keys.extend(
        pairs
            .into_iter()
            .map(|(manufacturer, supplier)| MatchKey::Both {
                manufacturer: manufacturer.to_owned(),
                supplier: supplier.to_owned(),
            }),
    );
    keys
}

fn name_match(row: &AutoshipRow, name: &str) -> NameMatch {
    let (own, other) = (letters(&row.supplier), letters(name));
    let common = own
        .chars()
        .zip(other.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let shorter = own.chars().count().min(other.chars().count());
    if !own.is_empty() && own == other {
        NameMatch::Equal
    } else if common >= 5 || (common == shorter && common >= 3) {
        NameMatch::Similar
    } else if other.len() >= 3 && letters(&row.key.description).contains(&other) {
        NameMatch::Mentioned
    } else {
        NameMatch::None
    }
}

/// A name's letters and digits in capitals: spelling differs in the rest.
fn letters(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;
    use crate::{
        query::test_support::query,
        row::{Figure, RowKey},
    };

    fn best(supplier: &str, description: &str, q1: &str, q2: &str) -> Result<Suggestion> {
        let query = query(&[
            "ACME PET,ACME PET,1,100,110,90",
            "ACME PET,ACME PET,2,200,210,190",
            "ACME PET,AGENT,1,7,8,9",
            "BRAND,AGENT,1,50,55,45",
            "BRAND,AGENT,2,60,65,55",
            "ODD NAME,ODD NAME,1,31.31,35,30",
            "MAKER,BOLT,1,41,42,43",
        ])?;
        let figure = |text: &str| -> Result<Figure> {
            Ok(if text.is_empty() {
                Figure::Empty
            } else {
                Figure::Number(text.parse()?)
            })
        };
        let row = AutoshipRow {
            row: 7,
            key: RowKey {
                supplier_id: "1".to_owned(),
                description: description.to_owned(),
            },
            supplier: supplier.to_owned(),
            currency: "EUR".to_owned(),
            figures: [figure(q1)?, figure(q2)?, Figure::Empty, Figure::Empty],
        };
        suggest(&row, &query, 2026)
            .into_iter()
            .next()
            .context("no suggestion")
    }

    fn manufacturer(name: &str) -> MatchKey {
        MatchKey::Manufacturer(name.to_owned())
    }

    fn supplier(name: &str) -> MatchKey {
        MatchKey::Supplier(name.to_owned())
    }

    #[test]
    fn test_suggest_prefers_figures_that_match() -> Result<()> {
        let found = best("Acme Pet", "Autoship - Sales Price", "100", "200")?;
        assert_eq!(found.rule.key, supplier("ACME PET"), "without the agent");
        assert_eq!(found.rule.basis, PriceBasis::Sales);
        assert_eq!(
            (found.evidence.exact, found.evidence.name),
            (2, NameMatch::Equal)
        );
        let found = best("Acme Pet", "Autoship - Sales Price", "107", "200")?;
        assert_eq!(found.rule.key, manufacturer("ACME PET"));
        Ok(())
    }

    #[test]
    fn test_suggest_finds_an_unrelated_name_by_its_figure() -> Result<()> {
        let found = best("Zebra", "Autoship - Sales Price", "31.31", "")?;
        assert_eq!(found.rule.key, manufacturer("ODD NAME"));
        assert_eq!(found.evidence.name, NameMatch::None);
        Ok(())
    }

    #[test]
    fn test_suggest_needs_both_for_one_brand_of_an_agent() -> Result<()> {
        let found = best("Agent", "Agent -> Brand - Autoship Sales Price", "50", "60")?;
        assert_eq!(
            found.rule.key,
            MatchKey::Both {
                manufacturer: "BRAND".to_owned(),
                supplier: "AGENT".to_owned(),
            }
        );
        Ok(())
    }

    #[test]
    fn test_suggest_uses_close_figures_and_names_without_an_exact_one() -> Result<()> {
        let found = best("Acme Pet Ltd.", "Autoship - List Price", "119", "211")?;
        assert_eq!(found.rule.key, manufacturer("ACME PET"));
        assert_eq!(found.rule.basis, PriceBasis::List);
        assert_eq!((found.evidence.exact, found.evidence.close), (0, 2));
        assert_eq!(found.evidence.name, NameMatch::Similar);
        let found = best("Acme Pet", "Autoship - Sales Price", "", "")?;
        assert_eq!(found.rule.key, manufacturer("ACME PET"), "names alone");
        let found = best("Bolt", "Autoship - Sales Price", "", "")?;
        assert_eq!(found.rule.key, supplier("BOLT"));
        Ok(())
    }

    #[test]
    fn test_suggest_works_out_a_basis_the_description_lacks() -> Result<()> {
        let found = best("Bolt", "Autoship", "43", "")?;
        assert_eq!(found.rule.basis, PriceBasis::Net1);
        Ok(())
    }

    #[test]
    fn test_suggest_has_nothing_without_evidence() {
        assert!(best("Zebra", "Autoship - Sales Price", "", "").is_err());
    }
}
