//! Remembers the user's decisions in a local SQLite database. The workbook
//! stays the master: the figures of checked copies
//! are kept only to show what changed.

mod accruals;
mod agreements;
mod backups;
mod contracts;
mod copies;
mod corrections;
mod discounts;
mod entries;
mod error;
mod findings;
mod outputs;
mod replaced;
mod reporting;
mod rules;
mod sap;
mod schema;
mod sources;
mod supplier;
mod tickets;

use std::{fs, path::Path};

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension};

pub use crate::{
    accruals::AccrualFile,
    agreements::{AgreementId, Offers, Recorded},
    backups::{Backup, BackupKind, Database, OpenedDatabase, mirror_backups},
    contracts::{ContractDecisions, ContractNote},
    copies::CheckedCopy,
    corrections::{Correction, SavedCorrection},
    entries::{Elsewhere, SavedEntries, SavedEntry},
    error::StoreError,
    findings::Accepted,
    outputs::{NewOutput, Output},
    reporting::SavedReporting,
    sap::SapFile,
    tickets::SavedTickets,
};

/// The setting that holds the autoshipment query.
const QUERY: &str = "autoship-query";

/// The open database.
#[derive(Debug)]
pub struct Store {
    connection: Connection,
}

impl Store {
    /// Opens the database file; creates it and its folder if needed.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)
                .with_context(|| format!("cannot create {}", folder.display()))?;
        }
        Connection::open(path)
            .context("SQLite cannot open it")
            .and_then(Self::prepare)
            .with_context(|| format!("cannot open the database {}", path.display()))
    }

    /// A database that is gone when it is dropped.
    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory().context("SQLite cannot start")?)
    }

    fn prepare(mut connection: Connection) -> Result<Self> {
        schema::migrate(&mut connection)?;
        Ok(Self { connection })
    }

    /// The saved autoshipment query.
    pub fn query(&self) -> Result<Option<String>> {
        self.setting(QUERY).context("cannot read the saved query")
    }

    /// Saves the autoshipment query in place of the one before.
    pub fn save_query(&self, text: &str) -> Result<()> {
        self.save_setting(QUERY, text)
            .context("cannot save the query")
    }

    fn setting(&self, name: &str) -> Result<Option<String>> {
        self.connection
            .query_row("SELECT value FROM setting WHERE name = ?1", [name], |row| {
                row.get(0)
            })
            .optional()
            .context("cannot read a setting")
    }

    fn save_setting(&self, name: &str, value: &str) -> Result<()> {
        self.connection
            .execute(
                "INSERT INTO setting (name, value) VALUES (?1, ?2)
                 ON CONFLICT (name) DO UPDATE SET value = excluded.value",
                [name, value],
            )
            .context("cannot save a setting")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_store_keeps_the_latest_query() -> Result<()> {
        let store = Store::in_memory()?;
        assert_eq!(store.query()?, None);
        store.save_query("SELECT 1")?;
        store.save_query("SELECT 'ü'\n;")?;
        assert_eq!(store.query()?.as_deref(), Some("SELECT 'ü'\n;"));
        Ok(())
    }
}
