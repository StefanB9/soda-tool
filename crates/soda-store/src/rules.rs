//! The user's decision for each autoshipment row.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use rusqlite::params;
use soda_core::{Decision, MatchKey, PriceBasis, RowKey, Rule};

use crate::{Store, StoreError};

impl Store {
    /// Every saved decision.
    pub fn decisions(&self) -> Result<BTreeMap<RowKey, Decision>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT supplier_id, description, manufacturer, supplier, basis
                 FROM autoship_rule",
            )
            .context("cannot read the saved rules")?;
        let rows = statement
            .query_map([], |row| {
                let key = RowKey {
                    supplier_id: row.get(0)?,
                    description: row.get(1)?,
                };
                Ok((key, row.get(2)?, row.get(3)?, row.get(4)?))
            })
            .context("cannot read the saved rules")?;
        rows.map(|row| {
            let (key, manufacturer, supplier, basis) =
                row.context("cannot read the saved rules")?;
            let decision = decision(manufacturer, supplier, basis)
                .ok_or_else(|| StoreError::BadRule(key.description.clone()))?;
            Ok((key, decision))
        })
        .collect()
    }

    /// Saves decisions in place of earlier ones for the same rows: all of
    /// them, or none if one fails.
    pub fn save_decisions<'a>(
        &mut self,
        decisions: impl IntoIterator<Item = (&'a RowKey, &'a Decision)>,
    ) -> Result<()> {
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        {
            let mut statement = transaction
                .prepare(
                    "INSERT OR REPLACE INTO autoship_rule
                     (supplier_id, description, manufacturer, supplier, basis)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .context("cannot save the rules")?;
            for (key, decision) in decisions {
                let (manufacturer, supplier, basis) = columns(decision);
                statement
                    .execute(params![
                        key.supplier_id,
                        key.description,
                        manufacturer,
                        supplier,
                        basis
                    ])
                    .with_context(|| format!("cannot save the rule for {}", key.description))?;
            }
        }
        transaction.commit().context("cannot save the rules")
    }
}

/// A decision's manufacturer, supplier and basis; all empty to skip the row.
fn columns(decision: &Decision) -> (Option<&str>, Option<&str>, Option<&str>) {
    let Decision::Use(Rule { key, basis }) = decision else {
        return (None, None, None);
    };
    let (manufacturer, supplier) = match key {
        MatchKey::Manufacturer(name) => (Some(name.as_str()), None),
        MatchKey::Supplier(name) => (None, Some(name.as_str())),
        MatchKey::Both {
            manufacturer,
            supplier,
        } => (Some(manufacturer.as_str()), Some(supplier.as_str())),
    };
    let basis = match basis {
        PriceBasis::Sales => "sales",
        PriceBasis::List => "list",
        PriceBasis::Net1 => "net1",
    };
    (manufacturer, supplier, Some(basis))
}

/// The reverse of [`columns`].
fn decision(
    manufacturer: Option<String>,
    supplier: Option<String>,
    basis: Option<String>,
) -> Option<Decision> {
    let key = match (manufacturer, supplier) {
        (None, None) => return basis.is_none().then_some(Decision::Skip),
        (Some(name), None) => MatchKey::Manufacturer(name),
        (None, Some(name)) => MatchKey::Supplier(name),
        (Some(manufacturer), Some(supplier)) => MatchKey::Both {
            manufacturer,
            supplier,
        },
    };
    let basis = match basis?.as_str() {
        "sales" => PriceBasis::Sales,
        "list" => PriceBasis::List,
        "net1" => PriceBasis::Net1,
        _ => return None,
    };
    Some(Decision::Use(Rule { key, basis }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(description: &str) -> RowKey {
        RowKey {
            supplier_id: "12".to_owned(),
            description: description.to_owned(),
        }
    }

    fn decisions() -> BTreeMap<RowKey, Decision> {
        let name = || "Näme's".to_owned();
        let rule = |key, basis| Decision::Use(Rule { key, basis });
        BTreeMap::from([
            (
                key("a"),
                rule(MatchKey::Manufacturer(name()), PriceBasis::Sales),
            ),
            (key("b"), rule(MatchKey::Supplier(name()), PriceBasis::List)),
            (
                key("c"),
                rule(
                    MatchKey::Both {
                        manufacturer: "M".to_owned(),
                        supplier: name(),
                    },
                    PriceBasis::Net1,
                ),
            ),
            (key("d"), Decision::Skip),
        ])
    }

    #[test]
    fn test_store_reads_back_every_kind_of_decision() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert_eq!(store.decisions()?, BTreeMap::new());
        let decisions = decisions();
        store.save_decisions(&decisions)?;
        assert_eq!(store.decisions()?, decisions);
        Ok(())
    }

    #[test]
    fn test_store_replaces_a_decision_and_keeps_the_others() -> Result<()> {
        let mut store = Store::in_memory()?;
        let mut expected = decisions();
        store.save_decisions(&expected)?;
        let changed = BTreeMap::from([(key("a"), Decision::Skip)]);
        store.save_decisions(&changed)?;
        expected.extend(changed);
        assert_eq!(store.decisions()?, expected);
        Ok(())
    }

    #[test]
    fn test_store_reports_a_rule_it_cannot_read() -> Result<()> {
        let store = Store::in_memory()?;
        store.connection.execute_batch(
            "PRAGMA ignore_check_constraints = 1;
             INSERT INTO autoship_rule VALUES ('1', 'odd', 'M', NULL, 'gross');",
        )?;
        let error = store.decisions().err().context("it was read")?;
        assert_eq!(
            error.downcast_ref(),
            Some(&StoreError::BadRule("odd".to_owned()))
        );
        Ok(())
    }
}
