//! The SQLite store.

mod adjustments;
mod base;
mod batches;
mod current;
mod figures;
mod insert;
mod rates;
mod reference;
mod repository;
#[cfg(test)]
pub(crate) mod test_support;

use std::path::Path;

use anyhow::{Context, Result};
use rust_decimal::Decimal;
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use crate::{Actor, Clock, StoreError};

/// The store in one SQLite file, migrated to the current schema on opening.
pub struct SqliteStore<C> {
    pool: SqlitePool,
    clock: C,
    actor: Actor,
}

impl<C: Clock> SqliteStore<C> {
    /// Opens the database at `path`, creating it if missing; `actor` and
    /// `clock` stamp every write.
    pub async fn open(path: &Path, clock: C, actor: Actor) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .connect_with(options)
            .await
            .with_context(|| format!("cannot open the store at {}", path.display()))?;
        Self::migrated(pool, clock, actor).await
    }

    /// A store in memory, for tests and trials: gone when dropped.
    pub async fn in_memory(clock: C, actor: Actor) -> Result<Self> {
        // Every connection to ":memory:" is its own database, so the pool keeps
        // exactly one, forever.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(
                SqliteConnectOptions::new()
                    .in_memory(true)
                    .foreign_keys(true),
            )
            .await
            .context("cannot open an in-memory store")?;
        Self::migrated(pool, clock, actor).await
    }

    async fn migrated(pool: SqlitePool, clock: C, actor: Actor) -> Result<Self> {
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .context("cannot bring the store to the current schema")?;
        Ok(Self { pool, clock, actor })
    }

    /// Closes the connections, waiting for writes to finish.
    pub async fn close(self) {
        self.pool.close().await;
    }

    /// The author and time to record on a write.
    fn stamp(&self) -> (String, String) {
        (self.actor.as_str().to_owned(), self.clock.now().to_string())
    }
}

/// Reads stored text back into a value, naming what was read if it fails.
pub(crate) fn parse<T: std::str::FromStr>(what: &'static str, value: &str) -> Result<T> {
    value.parse().map_err(|_| {
        anyhow::Error::new(StoreError::Corrupt {
            what,
            value: value.to_owned(),
        })
    })
}

/// A stored decimal.
pub(crate) fn decimal(what: &'static str, value: &str) -> Result<Decimal> {
    parse(what, value)
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use soda_core::{CompanyCode, Contractor, PurchasingOrg};

    use super::test_support::{store, within};
    use crate::{ContractorEntry, Repository};

    fn entry(code: &str, name: &str, org: &str) -> Result<ContractorEntry> {
        Ok(ContractorEntry {
            company_code: CompanyCode::new(code)?,
            contractor: Contractor::new(name)?,
            purchasing_org: PurchasingOrg::new(org)?,
        })
    }

    #[tokio::test]
    async fn test_store_starts_without_contractors() -> Result<()> {
        within(async {
            let store = store().await?;
            assert_eq!(store.contractors().await?, Vec::new());
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_store_sets_and_replaces_contractors() -> Result<()> {
        within(async {
            let store = store().await?;
            store
                .set_contractor(&entry("2000", "Retail SE", "ORG2")?)
                .await?;
            store
                .set_contractor(&entry("1000", "Retail AG", "ORG1")?)
                .await?;
            store
                .set_contractor(&entry("2000", "Retail SE", "ORG3")?)
                .await?;
            assert_eq!(
                store.contractors().await?,
                vec![
                    entry("1000", "Retail AG", "ORG1")?,
                    entry("2000", "Retail SE", "ORG3")?
                ]
            );
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_store_opens_a_file_and_keeps_its_data() -> Result<()> {
        within(async {
            let dir = std::env::temp_dir().join(format!("soda-store-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir)?;
            let path = dir.join("open.db");
            let _ = std::fs::remove_file(&path);
            {
                let store = super::SqliteStore::open(
                    &path,
                    super::test_support::clock(),
                    super::test_support::actor()?,
                )
                .await?;
                store
                    .set_contractor(&entry("1000", "Retail AG", "ORG1")?)
                    .await?;
                store.close().await;
            }
            let store = super::SqliteStore::open(
                &path,
                super::test_support::clock(),
                super::test_support::actor()?,
            )
            .await?;
            assert_eq!(store.contractors().await?.len(), 1);
            store.close().await;
            std::fs::remove_dir_all(&dir)?;
            Ok(())
        })
        .await
    }
}
