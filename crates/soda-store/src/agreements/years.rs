//! Agreements of another year that may still apply.

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, Transaction, params};
use soda_core::{LevelGroup, Maximum};

use super::READ;
use crate::Store;

const TAKE: &str = "cannot take over the agreements";

/// An agreement in the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgreementId {
    /// Shared levels.
    Levels(i64),
    /// A maximum.
    Maximum(i64),
}

impl AgreementId {
    fn parts(self) -> (bool, i64) {
        match self {
            Self::Levels(id) => (false, id),
            Self::Maximum(id) => (true, id),
        }
    }
}

/// What applied in another year and is not decided for this one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offers {
    /// The other year.
    pub year: u16,
    /// Conditions with shared levels.
    pub groups: Vec<(i64, LevelGroup)>,
    /// Maximum amounts.
    pub maximums: Vec<(i64, Maximum)>,
}

impl Offers {
    /// How many there are.
    pub fn len(&self) -> usize {
        self.groups.len() + self.maximums.len()
    }

    /// True if everything is decided.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn copy(transaction: &Transaction<'_>, year: u16, id: AgreementId) -> rusqlite::Result<()> {
    let steps: &[&str] = match id {
        AgreementId::Levels(_) => &[
            "INSERT INTO level_group (currency, year, copied_from)
             SELECT currency, ?1, id FROM level_group WHERE id = ?2",
            "INSERT INTO level_group_member
             SELECT condition, ?1, (SELECT max(id) FROM level_group WHERE year = ?1)
             FROM level_group_member
             WHERE level_group = ?2",
            "INSERT INTO level_group_level
             SELECT (SELECT max(id) FROM level_group WHERE year = ?1), number, start
             FROM level_group_level WHERE level_group = ?2",
            // The year it comes from knows it already.
            "INSERT INTO agreement_decision
             SELECT 0, (SELECT max(id) FROM level_group WHERE year = ?1), year
             FROM level_group WHERE id = ?2",
        ],
        AgreementId::Maximum(_) => &[
            "INSERT INTO maximum (currency, amount, year, copied_from)
             SELECT currency, amount, ?1, id FROM maximum WHERE id = ?2",
            "INSERT INTO maximum_member
             SELECT (SELECT max(id) FROM maximum WHERE year = ?1), condition
             FROM maximum_member WHERE maximum = ?2",
            "INSERT INTO agreement_decision
             SELECT 1, (SELECT max(id) FROM maximum WHERE year = ?1), year
             FROM maximum WHERE id = ?2",
        ],
    };
    for step in steps {
        transaction.execute(step, params![year, id.parts().1])?;
    }
    Ok(())
}

impl Store {
    /// What the year before had, or the nearest one before it. A year before
    /// everything that was recorded gets what the first year had.
    pub fn agreement_offers(&self, year: u16) -> Result<Offers> {
        let source: Option<u16> = self
            .connection
            .query_row(
                "WITH own AS (SELECT year, copied_from FROM level_group
                              UNION ALL SELECT year, copied_from FROM maximum)
                 SELECT coalesce(
                     (SELECT max(year) FROM own WHERE year < ?1),
                     (SELECT min(year) FROM own WHERE year > ?1 AND NOT EXISTS
                         (SELECT 1 FROM own WHERE year = ?1 AND copied_from IS NULL)))",
                [year],
                |row| row.get(0),
            )
            .context(READ)?;
        let Some(source) = source else {
            return Ok(Offers::default());
        };
        let mut offers = Offers {
            year: source,
            groups: self.groups(source)?,
            maximums: self.maximums(source)?,
        };
        let own = self.recorded(year)?;
        let mut open = Vec::with_capacity(offers.len());
        for (id, group) in &offers.groups {
            // Its conditions can share their levels only once.
            let is_free = own
                .groups
                .iter()
                .all(|(_, one)| one.members.is_disjoint(&group.members));
            if is_free && !self.is_decided(AgreementId::Levels(*id), year)? {
                open.push(AgreementId::Levels(*id));
            }
        }
        for (id, maximum) in &offers.maximums {
            let is_new = own
                .maximums
                .iter()
                .all(|(_, one)| one.members != maximum.members);
            if is_new && !self.is_decided(AgreementId::Maximum(*id), year)? {
                open.push(AgreementId::Maximum(*id));
            }
        }
        offers
            .groups
            .retain(|(id, _)| open.contains(&AgreementId::Levels(*id)));
        offers
            .maximums
            .retain(|(id, _)| open.contains(&AgreementId::Maximum(*id)));
        Ok(offers)
    }

    fn is_decided(&self, id: AgreementId, year: u16) -> Result<bool> {
        let (is_maximum, id) = id.parts();
        let found = self
            .connection
            .query_row(
                "SELECT 1 FROM agreement_decision
                 WHERE is_maximum = ?1 AND agreement = ?2 AND year = ?3",
                params![is_maximum, id, year],
                |_| Ok(()),
            )
            .optional()
            .context(READ)?;
        Ok(found.is_some())
    }

    /// Decides about agreements of another year: copies them if they apply in
    /// this one, too. They are not offered for it again.
    pub fn decide_agreements(
        &mut self,
        year: u16,
        agreements: &[AgreementId],
        apply: bool,
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(TAKE)?;
        for &agreement in agreements {
            if apply {
                copy(&transaction, year, agreement).context(TAKE)?;
            }
            let (is_maximum, id) = agreement.parts();
            transaction
                .execute(
                    "INSERT OR IGNORE INTO agreement_decision VALUES (?1, ?2, ?3)",
                    params![is_maximum, id, year],
                )
                .context(TAKE)?;
        }
        transaction.commit().context(TAKE)
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::*;

    fn group(members: &[&str]) -> LevelGroup {
        LevelGroup {
            members: members.iter().map(ToString::to_string).collect(),
            currency: "EUR".to_owned(),
            levels: vec![Decimal::ONE, Decimal::TEN],
        }
    }

    fn maximum(members: &[&str]) -> Maximum {
        Maximum {
            members: members.iter().map(ToString::to_string).collect(),
            currency: "EUR".to_owned(),
            amount: Decimal::ONE_HUNDRED,
        }
    }

    fn ids(offers: &Offers) -> Vec<AgreementId> {
        let groups = offers.groups.iter().map(|(id, _)| AgreementId::Levels(*id));
        let maximums = offers
            .maximums
            .iter()
            .map(|(id, _)| AgreementId::Maximum(*id));
        groups.chain(maximums).collect()
    }

    #[test]
    fn test_agreements_are_offered_until_they_are_decided() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert!(store.agreement_offers(2027)?.is_empty());
        store.save_group(2026, None, &group(&["W-1", "W-2"]))?;
        store.save_group(2026, None, &group(&["W-3", "W-4"]))?;
        store.save_maximum(2026, None, &maximum(&["W-1", "W-3"]))?;
        assert!(store.agreement_offers(2026)?.is_empty());
        let offers = store.agreement_offers(2027)?;
        assert_eq!((offers.year, offers.len()), (2026, 3));
        let [first, second, highest] = ids(&offers)[..] else {
            anyhow::bail!("{offers:?}");
        };
        store.decide_agreements(2027, &[first, highest], true)?;
        store.decide_agreements(2027, &[second], false)?;
        assert!(store.agreement_offers(2027)?.is_empty());
        let own = store.recorded(2027)?;
        assert_eq!(own.agreements().groups, [group(&["W-1", "W-2"])]);
        assert_eq!(own.agreements().maximums, [maximum(&["W-1", "W-3"])]);
        // A change stays in its year, and a removed one is not offered again.
        let (id, _) = own.groups.first().context("no group")?;
        store.save_group(2027, Some(*id), &group(&["W-1", "W-9"]))?;
        assert_eq!(store.recorded(2026)?.groups.len(), 2);
        let years = store.recorded_years()?;
        let years: Vec<_> = years
            .iter()
            .map(|(year, one)| (*year, one.groups.len()))
            .collect();
        assert_eq!(years, [(2026, 2), (2027, 1)]);
        assert!(store.agreement_offers(2026)?.is_empty());
        store.remove_group(*id)?;
        assert!(store.agreement_offers(2027)?.is_empty());
        Ok(())
    }

    #[test]
    fn test_agreements_of_a_later_year_are_offered_to_an_empty_one() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.save_maximum(2026, None, &maximum(&["W-1"]))?;
        store.save_maximum(2026, None, &maximum(&["W-2"]))?;
        let offers = store.agreement_offers(2025)?;
        assert_eq!((offers.year, offers.len()), (2026, 2));
        let first = ids(&offers).into_iter().take(1).collect::<Vec<_>>();
        store.decide_agreements(2025, &first, true)?;
        assert_eq!(store.agreement_offers(2025)?.len(), 1, "one is still open");
        // What was copied from 2026 is not offered to it, even if it changes.
        let own = store.recorded(2025)?;
        let (id, _) = own.maximums.first().context("no maximum")?;
        store.save_maximum(2025, Some(*id), &maximum(&["W-7"]))?;
        assert!(store.agreement_offers(2026)?.is_empty());
        Ok(())
    }

    #[test]
    fn test_agreements_with_conditions_in_use_are_not_offered() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.save_group(2026, None, &group(&["W-1", "W-2"]))?;
        store.save_maximum(2026, None, &maximum(&["W-1"]))?;
        store.save_group(2027, None, &group(&["W-2", "W-5"]))?;
        store.save_maximum(2027, None, &maximum(&["W-1"]))?;
        assert!(store.agreement_offers(2027)?.is_empty());
        Ok(())
    }
}
