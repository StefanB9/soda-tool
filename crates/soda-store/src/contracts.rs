//! What the user decided about contracts.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use rusqlite::params;
use soda_core::{ColumnChoices, ContractChoices};

use crate::Store;

const READ: &str = "cannot read what was decided about contracts";
const SAVE: &str = "cannot remember the decision about a contract";

/// Why a difference to a contract is fine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractNote {
    /// The user's reason.
    pub note: String,
    /// The day, counted from 1970-01-01.
    pub day: u32,
}

/// What was decided about contracts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractDecisions {
    /// The workbook's supplier by the name in the contract.
    pub suppliers: BTreeMap<String, String>,
    /// The rows of conditions.
    pub choices: ContractChoices,
    /// The differences that are fine, by their keys.
    pub notes: BTreeMap<String, ContractNote>,
    /// The files of contracts that are not signed yet.
    pub unsigned: BTreeSet<String>,
    /// The columns of values, by the file of the contract.
    pub columns: BTreeMap<String, ColumnChoices>,
}

impl Store {
    /// Everything that was decided about contracts and the workbook of a year.
    pub fn contract_decisions(&self, year: u16) -> Result<ContractDecisions> {
        let mut decisions = ContractDecisions::default();
        let mut statement = self
            .connection
            .prepare("SELECT name, supplier FROM contract_supplier")
            .context(READ)?;
        let mut rows = statement.query([]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let name = row.get(0).context(READ)?;
            decisions.suppliers.insert(name, row.get(1).context(READ)?);
        }
        let mut statement = self
            .connection
            .prepare("SELECT condition, member FROM contract_row WHERE year = ?1")
            .context(READ)?;
        let mut rows = statement.query([year]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let condition = row.get(0).context(READ)?;
            let member = row.get(1).context(READ)?;
            let chosen: &mut BTreeSet<String> = decisions.choices.entry(condition).or_default();
            chosen.insert(member);
        }
        let mut statement = self
            .connection
            .prepare("SELECT finding, note, day FROM contract_note WHERE year = ?1")
            .context(READ)?;
        let mut rows = statement.query([year]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let finding = row.get(0).context(READ)?;
            let note = ContractNote {
                note: row.get(1).context(READ)?,
                day: row.get(2).context(READ)?,
            };
            decisions.notes.insert(finding, note);
        }
        let mut statement = self
            .connection
            .prepare("SELECT file, value, label FROM contract_column")
            .context(READ)?;
        let mut rows = statement.query([]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let file = row.get(0).context(READ)?;
            let value = row.get(1).context(READ)?;
            let values = decisions.columns.entry(file).or_default();
            let labels = values.entry(value).or_default();
            labels.insert(row.get(2).context(READ)?);
        }
        decisions.unsigned = self
            .connection
            .prepare("SELECT file FROM unsigned_contract")
            .context(READ)?
            .query_map([], |row| row.get(0))
            .context(READ)?
            .collect::<Result<_, _>>()
            .context(READ)?;
        Ok(decisions)
    }

    /// Remembers whether the contract in a file is signed.
    pub fn save_contract_signed(&self, file: &str, is_signed: bool) -> Result<()> {
        let change = if is_signed {
            "DELETE FROM unsigned_contract WHERE file = ?1"
        } else {
            "INSERT OR IGNORE INTO unsigned_contract VALUES (?1)"
        };
        self.connection.execute(change, [file]).context(SAVE)?;
        Ok(())
    }

    /// Remembers the columns of a value in a file; none lets the app decide.
    pub fn save_contract_columns(
        &mut self,
        file: &str,
        value: &str,
        labels: &BTreeSet<String>,
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        transaction
            .execute(
                "DELETE FROM contract_column WHERE file = ?1 AND value = ?2",
                [file, value],
            )
            .context(SAVE)?;
        for label in labels {
            transaction
                .execute(
                    "INSERT INTO contract_column (file, value, label) VALUES (?1, ?2, ?3)",
                    [file, value, label],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Remembers the supplier of the contracts with a name.
    pub fn save_contract_supplier(&self, name: &str, supplier: &str) -> Result<()> {
        self.connection
            .execute(
                "INSERT OR REPLACE INTO contract_supplier (name, supplier) VALUES (?1, ?2)",
                [name, supplier],
            )
            .context(SAVE)?;
        Ok(())
    }

    /// Remembers the rows of a condition; none lets the app look again.
    pub fn save_contract_rows(
        &mut self,
        year: u16,
        condition: &str,
        members: &BTreeSet<String>,
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        transaction
            .execute(
                "DELETE FROM contract_row WHERE year = ?1 AND condition = ?2",
                params![year, condition],
            )
            .context(SAVE)?;
        for member in members {
            transaction
                .execute(
                    "INSERT INTO contract_row (year, condition, member) VALUES (?1, ?2, ?3)",
                    params![year, condition, member],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Remembers why a difference is fine.
    pub fn save_contract_note(&self, year: u16, finding: &str, note: &ContractNote) -> Result<()> {
        self.connection
            .execute(
                "INSERT OR REPLACE INTO contract_note (year, finding, note, day)
                 VALUES (?1, ?2, ?3, ?4)",
                (year, finding, &note.note, note.day),
            )
            .context(SAVE)?;
        Ok(())
    }

    /// Forgets that a difference is fine.
    pub fn forget_contract_note(&self, year: u16, finding: &str) -> Result<()> {
        self.connection
            .execute(
                "DELETE FROM contract_note WHERE year = ?1 AND finding = ?2",
                params![year, finding],
            )
            .context(SAVE)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_contracts_are_signed_until_the_user_says_otherwise() -> Result<()> {
        let store = Store::in_memory()?;
        for file in ["a.pdf", "a.pdf", "b.pdf"] {
            store.save_contract_signed(file, false)?;
        }
        store.save_contract_signed("a.pdf", true)?;
        let unsigned = store.contract_decisions(2026)?.unsigned;
        assert_eq!(unsigned, BTreeSet::from(["b.pdf".to_owned()]));
        Ok(())
    }

    #[test]
    fn test_columns_are_kept_for_each_file() -> Result<()> {
        let mut store = Store::in_memory()?;
        let labels = |labels: &[&str]| -> BTreeSet<String> {
            labels.iter().map(ToString::to_string).collect()
        };
        store.save_contract_columns("a.pdf", "promo", &labels(&["UK"]))?;
        store.save_contract_columns("a.pdf", "promo", &labels(&["EU", "CH"]))?;
        store.save_contract_columns("a.pdf", "fair", &labels(&["UK"]))?;
        store.save_contract_columns("a.pdf", "fair", &BTreeSet::new())?;
        store.save_contract_columns("b.pdf", "promo", &labels(&["UK"]))?;
        let expected = BTreeMap::from([
            (
                "a.pdf".to_owned(),
                ColumnChoices::from([("promo".to_owned(), labels(&["CH", "EU"]))]),
            ),
            (
                "b.pdf".to_owned(),
                ColumnChoices::from([("promo".to_owned(), labels(&["UK"]))]),
            ),
        ]);
        assert_eq!(store.contract_decisions(2026)?.columns, expected);
        Ok(())
    }

    #[test]
    fn test_contract_decisions_are_kept_and_replaced() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert_eq!(
            store.contract_decisions(2026)?,
            ContractDecisions::default()
        );
        store.save_contract_supplier("Acme on Sea", "Bolt")?;
        store.save_contract_supplier("Acme on Sea", "Acme")?;
        let members = |members: &[&str]| -> BTreeSet<String> {
            members.iter().map(ToString::to_string).collect()
        };
        store.save_contract_rows(2026, "bonus", &members(&["W-1"]))?;
        store.save_contract_rows(2026, "bonus", &members(&["W-2", "W-3"]))?;
        store.save_contract_rows(2026, "promo", &members(&["W-1"]))?;
        store.save_contract_rows(2026, "promo", &BTreeSet::new())?;
        let note = |note: &str| ContractNote {
            note: note.to_owned(),
            day: 20_000,
        };
        store.save_contract_note(2026, "a", &note("agreed"))?;
        store.save_contract_note(2026, "a", &note("agreed by mail"))?;
        store.save_contract_note(2026, "b", &note("later"))?;
        store.forget_contract_note(2026, "b")?;
        let expected = ContractDecisions {
            suppliers: BTreeMap::from([("Acme on Sea".to_owned(), "Acme".to_owned())]),
            choices: BTreeMap::from([("bonus".to_owned(), members(&["W-2", "W-3"]))]),
            notes: BTreeMap::from([("a".to_owned(), note("agreed by mail"))]),
            ..ContractDecisions::default()
        };
        assert_eq!(store.contract_decisions(2026)?, expected);
        Ok(())
    }
}
