//! The findings the user accepted.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use rusqlite::{Transaction, params};
use rust_decimal::Decimal;
use soda_core::{Acceptance, Quarter};

use crate::{Store, StoreError};

const DELETE: &str =
    "DELETE FROM accepted_finding WHERE year = ?1 AND quarter = ?2 AND finding = ?3";

/// A finding the user accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    /// The quarter it was accepted for.
    pub quarter: Quarter,
    /// What was accepted.
    pub finding: Acceptance,
    /// Why.
    pub reason: String,
    /// When, in days from 1970-01-01.
    pub day: u32,
}

impl Store {
    /// Every accepted finding, the latest quarter first.
    pub fn accepted(&self) -> Result<Vec<Accepted>> {
        const CONTEXT: &str = "cannot read the accepted findings";
        let mut members = self
            .connection
            .prepare(
                "SELECT member FROM accepted_member
                 WHERE year = ?1 AND quarter = ?2 AND finding = ?3",
            )
            .context(CONTEXT)?;
        let mut statement = self
            .connection
            .prepare(
                "SELECT year, quarter, finding, reason, accepted_on, effect FROM accepted_finding
                 ORDER BY year DESC, quarter DESC, finding",
            )
            .context(CONTEXT)?;
        let mut rows = statement.query([]).context(CONTEXT)?;
        let mut accepted = Vec::new();
        while let Some(row) = rows.next().context(CONTEXT)? {
            let (year, number): (u16, u8) = (row.get(0)?, row.get(1)?);
            let key: String = row.get(2)?;
            let effect: Option<String> = row.get(5)?;
            let bad = || StoreError::BadFinding(key.clone());
            let quarter = Quarter::new(year, number).ok_or_else(bad)?;
            let effect = effect
                .map(|text| text.parse::<Decimal>())
                .transpose()
                .map_err(|_| bad())?;
            let members = members
                .query_map(params![year, number, key], |row| row.get(0))
                .and_then(Iterator::collect::<rusqlite::Result<BTreeSet<String>>>)
                .context(CONTEXT)?;
            accepted.push(Accepted {
                quarter,
                reason: row.get(3)?,
                day: row.get(4)?,
                finding: Acceptance {
                    key,
                    members,
                    effect,
                },
            });
        }
        Ok(accepted)
    }

    /// Accepts a finding for a quarter, in place of an earlier acceptance.
    pub fn accept(&mut self, accepted: &Accepted) -> Result<()> {
        self.accept_all(std::slice::from_ref(accepted))
    }

    /// Accepts several findings, or none if one of them fails.
    pub fn accept_all(&mut self, accepted: &[Accepted]) -> Result<()> {
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        for accepted in accepted {
            save(&transaction, accepted)?;
        }
        transaction.commit().context(SAVING)
    }

    /// Takes back what was accepted for a quarter.
    pub fn undo_accepted(&self, quarter: Quarter, key: &str) -> Result<()> {
        self.connection
            .execute(DELETE, params![quarter.year(), quarter.number(), key])
            .context("cannot take back the accepted finding")?;
        Ok(())
    }
}

const SAVING: &str = "cannot save the accepted finding";

/// Saves one accepted finding.
fn save(transaction: &Transaction<'_>, accepted: &Accepted) -> Result<()> {
    let Accepted {
        quarter,
        finding,
        reason,
        day,
    } = accepted;
    let (year, number) = (quarter.year(), quarter.number());
    // Its members go with it.
    transaction
        .execute(DELETE, params![year, number, finding.key])
        .context(SAVING)?;
    transaction
        .execute(
            "INSERT INTO accepted_finding VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                year,
                number,
                finding.key,
                reason,
                day,
                finding.effect.map(|effect| effect.to_string())
            ],
        )
        .context(SAVING)?;
    for member in &finding.members {
        transaction
            .execute(
                "INSERT INTO accepted_member VALUES (?1, ?2, ?3, ?4)",
                params![year, number, finding.key, member],
            )
            .context(SAVING)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn accepted(number: u8, key: &str, members: &[&str]) -> Result<Accepted> {
        Ok(Accepted {
            quarter: Quarter::new(2026, number).context("a valid quarter")?,
            finding: Acceptance {
                key: key.to_owned(),
                members: members.iter().map(ToString::to_string).collect(),
                effect: Some(Decimal::new(1050, 2)),
            },
            reason: "agreed".to_owned(),
            day: 20_000,
        })
    }

    #[test]
    fn test_accept_replaces_and_undo_removes_one_quarter() -> Result<()> {
        let mut store = Store::in_memory()?;
        let earlier = accepted(2, "period", &["a"])?;
        store.accept(&earlier)?;
        store.accept(&accepted(3, "period", &["a", "b"])?)?;
        let mut latest = accepted(3, "period", &["b"])?;
        latest.finding.effect = None;
        store.accept(&latest)?;
        assert_eq!(store.accepted()?, [latest.clone(), earlier.clone()]);
        store.undo_accepted(latest.quarter, "period")?;
        assert_eq!(store.accepted()?, std::slice::from_ref(&earlier));
        // Nothing of it is left behind.
        latest.finding.members.clear();
        store.accept(&latest)?;
        assert_eq!(store.accepted()?, [latest, earlier]);
        Ok(())
    }

    #[test]
    fn test_accepted_names_an_unreadable_entry() -> Result<()> {
        let store = Store::in_memory()?;
        store.connection.execute(
            "INSERT INTO accepted_finding VALUES (2026, 3, 'period', '', 1, 'much')",
            [],
        )?;
        let error = store.accepted().err().context("it was read")?;
        assert_eq!(
            error.downcast_ref(),
            Some(&StoreError::BadFinding("period".to_owned()))
        );
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_accepted_returns_what_was_saved(
            number in 1_u8..=4,
            key in ".{1,12}",
            members in proptest::collection::btree_set(".{0,8}", 0..5),
            effect in proptest::option::of((any::<i64>(), 0_u32..6)),
            reason in ".{0,20}",
            day in 0_u32..100_000,
        ) {
            let saved = (|| {
                let entry = Accepted {
                    quarter: Quarter::new(2026, number).context("a valid quarter")?,
                    finding: Acceptance {
                        key,
                        members,
                        effect: effect.map(|(digits, scale)| Decimal::new(digits, scale)),
                    },
                    reason,
                    day,
                };
                let mut store = Store::in_memory()?;
                store.accept(&entry)?;
                anyhow::Ok((store.accepted()?, entry))
            })();
            match saved {
                Ok((read, entry)) => prop_assert_eq!(read, [entry]),
                Err(error) => prop_assert!(false, "{error:#}"),
            }
        }
    }
}
