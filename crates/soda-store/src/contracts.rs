//! What the user decided about contracts.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use soda_core::ContractChoices;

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
}

impl Store {
    /// Everything that was decided about contracts.
    pub fn contract_decisions(&self) -> Result<ContractDecisions> {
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
            .prepare("SELECT condition, member FROM contract_row")
            .context(READ)?;
        let mut rows = statement.query([]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let condition = row.get(0).context(READ)?;
            let member = row.get(1).context(READ)?;
            let chosen: &mut BTreeSet<String> = decisions.choices.entry(condition).or_default();
            chosen.insert(member);
        }
        let mut statement = self
            .connection
            .prepare("SELECT finding, note, day FROM contract_note")
            .context(READ)?;
        let mut rows = statement.query([]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let finding = row.get(0).context(READ)?;
            let note = ContractNote {
                note: row.get(1).context(READ)?,
                day: row.get(2).context(READ)?,
            };
            decisions.notes.insert(finding, note);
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
        condition: &str,
        members: &BTreeSet<String>,
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        transaction
            .execute("DELETE FROM contract_row WHERE condition = ?1", [condition])
            .context(SAVE)?;
        for member in members {
            transaction
                .execute(
                    "INSERT INTO contract_row (condition, member) VALUES (?1, ?2)",
                    [condition, member],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Remembers why a difference is fine.
    pub fn save_contract_note(&self, finding: &str, note: &ContractNote) -> Result<()> {
        self.connection
            .execute(
                "INSERT OR REPLACE INTO contract_note (finding, note, day) VALUES (?1, ?2, ?3)",
                (finding, &note.note, note.day),
            )
            .context(SAVE)?;
        Ok(())
    }

    /// Forgets that a difference is fine.
    pub fn forget_contract_note(&self, finding: &str) -> Result<()> {
        self.connection
            .execute("DELETE FROM contract_note WHERE finding = ?1", [finding])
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
        let unsigned = store.contract_decisions()?.unsigned;
        assert_eq!(unsigned, BTreeSet::from(["b.pdf".to_owned()]));
        Ok(())
    }

    #[test]
    fn test_contract_decisions_are_kept_and_replaced() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert_eq!(store.contract_decisions()?, ContractDecisions::default());
        store.save_contract_supplier("Acme on Sea", "Bolt")?;
        store.save_contract_supplier("Acme on Sea", "Acme")?;
        let members = |members: &[&str]| -> BTreeSet<String> {
            members.iter().map(ToString::to_string).collect()
        };
        store.save_contract_rows("bonus", &members(&["W-1"]))?;
        store.save_contract_rows("bonus", &members(&["W-2", "W-3"]))?;
        store.save_contract_rows("promo", &members(&["W-1"]))?;
        store.save_contract_rows("promo", &BTreeSet::new())?;
        let note = |note: &str| ContractNote {
            note: note.to_owned(),
            day: 20_000,
        };
        store.save_contract_note("a", &note("agreed"))?;
        store.save_contract_note("a", &note("agreed by mail"))?;
        store.save_contract_note("b", &note("later"))?;
        store.forget_contract_note("b")?;
        let expected = ContractDecisions {
            suppliers: BTreeMap::from([("Acme on Sea".to_owned(), "Acme".to_owned())]),
            choices: BTreeMap::from([("bonus".to_owned(), members(&["W-2", "W-3"]))]),
            notes: BTreeMap::from([("a".to_owned(), note("agreed by mail"))]),
            ..ContractDecisions::default()
        };
        assert_eq!(store.contract_decisions()?, expected);
        Ok(())
    }
}
