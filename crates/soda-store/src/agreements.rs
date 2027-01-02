//! What the user recorded about conditions that belong together.

mod years;

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, Transaction, params};
use rust_decimal::Decimal;
use soda_core::{Agreements, LevelGroup, Maximum, YearRate};

pub use self::years::{AgreementId, Offers};
use crate::{Store, StoreError};

/// The recorded agreements with their numbers in the database.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recorded {
    /// Conditions with shared levels.
    pub groups: Vec<(i64, LevelGroup)>,
    /// Maximum amounts.
    pub maximums: Vec<(i64, Maximum)>,
    /// Exchange rates of earlier years.
    pub rates: Vec<(i64, YearRate)>,
}

impl Recorded {
    /// The agreements alone, to calculate with.
    pub fn agreements(&self) -> Agreements {
        Agreements {
            groups: self.groups.iter().map(|(_, group)| group.clone()).collect(),
            maximums: self.maximums.iter().map(|(_, one)| one.clone()).collect(),
            rates: self.rates.iter().map(|(_, rate)| rate.clone()).collect(),
        }
    }
}

const READ: &str = "cannot read the recorded agreements";
const SAVE_GROUP: &str = "cannot record the shared levels";
const SAVE_MAXIMUM: &str = "cannot record the maximum";

fn amount(text: &str) -> Result<Decimal> {
    let bad = |_| StoreError::BadAmount(text.to_owned());
    Ok(text.parse().map_err(bad)?)
}

/// Which agreement of another year this one was taken from.
fn copied_from(
    transaction: &Transaction<'_>,
    table: &str,
    id: Option<i64>,
) -> rusqlite::Result<Option<i64>> {
    let query = format!("SELECT copied_from FROM {table} WHERE id = ?1");
    let found = transaction.query_row(&query, [id], |row| row.get(0));
    Ok(found.optional()?.flatten())
}

impl Store {
    /// What applies in a year, the oldest first. The rates are those of every
    /// year, because they are about the year before.
    pub fn recorded(&self, year: u16) -> Result<Recorded> {
        Ok(Recorded {
            groups: self.groups(year)?,
            maximums: self.maximums(year)?,
            rates: self.rates()?,
        })
    }

    /// The same for every year that has any.
    pub fn recorded_years(&self) -> Result<BTreeMap<u16, Recorded>> {
        let mut statement = self
            .connection
            .prepare("SELECT year FROM level_group UNION SELECT year FROM maximum")
            .context(READ)?;
        let years: Vec<u16> = statement
            .query_map([], |row| row.get(0))
            .and_then(Iterator::collect)
            .context(READ)?;
        years
            .into_iter()
            .map(|year| Ok((year, self.recorded(year)?)))
            .collect()
    }

    fn groups(&self, year: u16) -> Result<Vec<(i64, LevelGroup)>> {
        let mut groups = Vec::new();
        let query = "SELECT id, currency FROM level_group WHERE year = ?1 ORDER BY id";
        for (id, currency) in self.numbered(query, year)? {
            let levels = self
                .texts(
                    "SELECT start FROM level_group_level WHERE level_group = ?1 ORDER BY number",
                    id,
                )?
                .iter()
                .map(|level| amount(level))
                .collect::<Result<_>>()?;
            let members = self.texts(
                "SELECT condition FROM level_group_member WHERE level_group = ?1",
                id,
            )?;
            let group = LevelGroup {
                members: members.into_iter().collect(),
                currency,
                levels,
            };
            groups.push((id, group));
        }
        Ok(groups)
    }

    fn maximums(&self, year: u16) -> Result<Vec<(i64, Maximum)>> {
        let mut maximums = Vec::new();
        let query = "SELECT id, currency FROM maximum WHERE year = ?1 ORDER BY id";
        for (id, currency) in self.numbered(query, year)? {
            let highest = self.texts("SELECT amount FROM maximum WHERE id = ?1", id)?;
            let members = self.texts(
                "SELECT condition FROM maximum_member WHERE maximum = ?1",
                id,
            )?;
            let maximum = Maximum {
                members: members.into_iter().collect(),
                currency,
                amount: amount(&highest.concat())?,
            };
            maximums.push((id, maximum));
        }
        Ok(maximums)
    }

    fn rates(&self) -> Result<Vec<(i64, YearRate)>> {
        let mut statement = self
            .connection
            .prepare("SELECT id, year, currency, rate FROM year_rate ORDER BY id")
            .context(READ)?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .context(READ)?;
        rows.map(|row| {
            let (id, year, currency, rate): (_, _, _, String) = row.context(READ)?;
            let rate = amount(&rate)?;
            Ok((
                id,
                YearRate {
                    year,
                    currency,
                    rate,
                },
            ))
        })
        .collect()
    }

    /// The rows of a query about a year for a number and a text.
    fn numbered(&self, query: &str, year: u16) -> Result<Vec<(i64, String)>> {
        let mut statement = self.connection.prepare(query).context(READ)?;
        statement
            .query_map([year], |row| Ok((row.get(0)?, row.get(1)?)))
            .and_then(Iterator::collect)
            .context(READ)
    }

    /// The texts that belong to an agreement.
    fn texts(&self, query: &str, id: i64) -> Result<Vec<String>> {
        let mut statement = self.connection.prepare(query).context(READ)?;
        statement
            .query_map([id], |row| row.get(0))
            .and_then(Iterator::collect)
            .context(READ)
    }

    /// Records shared levels of a year, in place of those with the number
    /// `old`.
    pub fn save_group(&mut self, year: u16, old: Option<i64>, group: &LevelGroup) -> Result<()> {
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        let copied = copied_from(&transaction, "level_group", old).context(SAVE_GROUP)?;
        // Its members and levels go with it.
        transaction
            .execute("DELETE FROM level_group WHERE id = ?1", [old])
            .and_then(|_| {
                transaction.execute(
                    "INSERT INTO level_group VALUES (?1, ?2, ?3, ?4)",
                    params![old, group.currency, year, copied],
                )
            })
            .context(SAVE_GROUP)?;
        let id = transaction.last_insert_rowid();
        for member in &group.members {
            let added = transaction
                .execute(
                    "INSERT INTO level_group_member VALUES (?1, ?2, ?3)
                     ON CONFLICT (condition, year) DO NOTHING",
                    params![member, year, id],
                )
                .context(SAVE_GROUP)?;
            ensure!(
                added == 1,
                "{SAVE_GROUP}; \"{member}\" already shares its levels with others"
            );
        }
        for (number, level) in (1_i64..).zip(&group.levels) {
            transaction
                .execute(
                    "INSERT INTO level_group_level VALUES (?1, ?2, ?3)",
                    params![id, number, level.to_string()],
                )
                .context(SAVE_GROUP)?;
        }
        transaction.commit().context(SAVE_GROUP)
    }

    /// Records a maximum of a year, in place of the one with the number `old`.
    pub fn save_maximum(&mut self, year: u16, old: Option<i64>, maximum: &Maximum) -> Result<()> {
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        let copied = copied_from(&transaction, "maximum", old).context(SAVE_MAXIMUM)?;
        transaction
            .execute("DELETE FROM maximum WHERE id = ?1", [old])
            .and_then(|_| {
                transaction.execute(
                    "INSERT INTO maximum VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        old,
                        maximum.currency,
                        maximum.amount.to_string(),
                        year,
                        copied
                    ],
                )
            })
            .context(SAVE_MAXIMUM)?;
        let id = transaction.last_insert_rowid();
        for member in &maximum.members {
            transaction
                .execute(
                    "INSERT INTO maximum_member VALUES (?1, ?2)",
                    params![id, member],
                )
                .context(SAVE_MAXIMUM)?;
        }
        transaction.commit().context(SAVE_MAXIMUM)
    }

    /// Records the rate of a year, in place of an earlier one.
    pub fn save_rate(&self, rate: &YearRate) -> Result<()> {
        self.connection
            .execute(
                "INSERT INTO year_rate (year, currency, rate) VALUES (?1, ?2, ?3)
                 ON CONFLICT (year, currency) DO UPDATE SET rate = excluded.rate",
                params![rate.year, rate.currency, rate.rate.to_string()],
            )
            .context("cannot record the exchange rate")?;
        Ok(())
    }

    /// Forgets the rate of a year.
    pub fn remove_rate(&self, id: i64) -> Result<()> {
        self.connection
            .execute("DELETE FROM year_rate WHERE id = ?1", [id])
            .context("cannot remove the exchange rate")?;
        Ok(())
    }

    /// Forgets shared levels.
    pub fn remove_group(&self, id: i64) -> Result<()> {
        self.connection
            .execute("DELETE FROM level_group WHERE id = ?1", [id])
            .context("cannot remove the shared levels")?;
        Ok(())
    }

    /// Forgets a maximum.
    pub fn remove_maximum(&self, id: i64) -> Result<()> {
        self.connection
            .execute("DELETE FROM maximum WHERE id = ?1", [id])
            .context("cannot remove the maximum")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use proptest::{prelude::*, test_runner::TestRunner};

    use super::*;

    fn group(members: &[&str], levels: &[i64]) -> LevelGroup {
        LevelGroup {
            members: members.iter().map(ToString::to_string).collect(),
            currency: "USD".to_owned(),
            levels: levels.iter().map(|level| Decimal::new(*level, 2)).collect(),
        }
    }

    fn maximum(members: &[&str], amount: i64) -> Maximum {
        Maximum {
            members: members.iter().map(ToString::to_string).collect(),
            currency: "EUR".to_owned(),
            amount: Decimal::new(amount, 2),
        }
    }

    #[test]
    fn test_recorded_agreements_are_replaced_and_removed() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert_eq!(store.recorded(2026)?, Recorded::default());
        // Ten levels: their order is not the order of their texts.
        let levels = [0, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50];
        store.save_group(2026, None, &group(&["W-1", "W-2"], &levels))?;
        store.save_maximum(2026, None, &maximum(&["W-1", "W-3"], 23_000_000))?;
        let recorded = store.recorded(2026)?;
        let expected = Agreements {
            groups: vec![group(&["W-1", "W-2"], &levels)],
            maximums: vec![maximum(&["W-1", "W-3"], 23_000_000)],
            rates: Vec::new(),
        };
        assert_eq!(recorded.agreements(), expected);
        let (first, _) = recorded.groups.first().context("no group")?;
        let (highest, _) = recorded.maximums.first().context("no maximum")?;
        store.save_group(2026, Some(*first), &group(&["W-2", "W-4"], &[7]))?;
        store.save_maximum(2026, Some(*highest), &maximum(&["W-3"], 5))?;
        let changed = store.recorded(2026)?;
        assert_eq!(changed.agreements().groups, [group(&["W-2", "W-4"], &[7])]);
        assert_eq!(changed.agreements().maximums, [maximum(&["W-3"], 5)]);
        let (second, _) = changed.groups.first().context("no group")?;
        let (lower, _) = changed.maximums.first().context("no maximum")?;
        store.remove_group(*second)?;
        store.remove_maximum(*lower)?;
        assert_eq!(store.recorded(2026)?, Recorded::default());
        // Nothing is left behind that would block the conditions.
        store.save_group(2026, None, &group(&["W-2", "W-4"], &[7]))
    }

    #[test]
    fn test_save_rate_keeps_one_rate_per_year_and_currency() -> Result<()> {
        let store = Store::in_memory()?;
        let rate = |year, currency: &str, rate| YearRate {
            year,
            currency: currency.to_owned(),
            rate: Decimal::new(rate, 5),
        };
        store.save_rate(&rate(2025, "USD", 5))?;
        store.save_rate(&rate(2025, "GBP", 87_654))?;
        store.save_rate(&rate(2024, "USD", 108_000))?;
        store.save_rate(&rate(2025, "USD", 123_456))?;
        let expected = [
            rate(2025, "USD", 123_456),
            rate(2025, "GBP", 87_654),
            rate(2024, "USD", 108_000),
        ];
        let recorded = store.recorded(2026)?;
        assert_eq!(recorded.agreements().rates, expected);
        let (first, _) = recorded.rates.first().context("no rate")?;
        store.remove_rate(*first)?;
        assert_eq!(store.recorded(2026)?.agreements().rates, expected[1..]);
        Ok(())
    }

    #[test]
    fn test_save_group_refuses_a_condition_of_another_group() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.save_group(2026, None, &group(&["W-1", "W-2"], &[1]))?;
        let error = store
            .save_group(2026, None, &group(&["W-2", "W-3"], &[1]))
            .err()
            .context("it was accepted")?;
        assert_eq!(
            error.to_string(),
            "cannot record the shared levels; \"W-2\" already shares its levels with others"
        );
        assert_eq!(store.recorded(2026)?.groups.len(), 1, "nothing changed");
        Ok(())
    }

    #[test]
    fn test_recorded_keeps_every_digit() -> Result<()> {
        // One database for all cases: building it takes longer than the test.
        let store = RefCell::new(Store::in_memory()?);
        let levels = prop::collection::vec((any::<i64>(), 0_u32..12), 1..11);
        let mut runner = TestRunner::new(ProptestConfig::with_cases(1000));
        runner.run(&levels, |levels| {
            let saved = LevelGroup {
                levels: levels
                    .into_iter()
                    .map(|(number, scale)| Decimal::new(number, scale))
                    .collect(),
                ..group(&["W-1", "Acme: Bonus"], &[])
            };
            let mut store = store.borrow_mut();
            let read = store
                .save_group(2026, Some(1), &saved)
                .and_then(|()| store.recorded(2026));
            let read = read.map_err(|error| TestCaseError::fail(error.to_string()))?;
            prop_assert_eq!(read.agreements().groups, vec![saved]);
            Ok(())
        })?;
        Ok(())
    }
}
