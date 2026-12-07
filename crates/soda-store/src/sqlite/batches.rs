//! Recording and listing import batches.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use soda_core::Month;

use super::{SqliteStore, insert, parse};
use crate::{BatchId, BatchReceipt, BatchSummary, Clock, NewBatch, Source, StoreError};

impl<C: Clock> SqliteStore<C> {
    pub(super) async fn write_batch(&self, batch: &NewBatch) -> Result<BatchReceipt> {
        if batch.rows.is_empty() {
            return Err(StoreError::EmptyBatch.into());
        }
        let months = batch
            .rows
            .months()
            .context("cannot list the batch's months")?;
        let (by, at) = self.stamp();
        let (source, scope) = (batch.rows.source().as_str(), batch.rows.scope());
        let rows = i64::try_from(batch.rows.len()).context("too many rows")?;
        let mut tx = self.pool.begin().await.context("cannot start the import")?;
        let id = sqlx::query_scalar!(
            "INSERT INTO import_batch (source, scope, file, sheet, row_count, created_by, \
             created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id",
            source,
            scope,
            batch.file,
            batch.sheet,
            rows,
            by,
            at
        )
        .fetch_one(&mut *tx)
        .await
        .context("cannot record the batch")?;
        for month in &months {
            let month = month.to_string();
            sqlx::query!(
                "INSERT INTO batch_month (batch_id, month) VALUES (?, ?)",
                id,
                month
            )
            .execute(&mut *tx)
            .await
            .with_context(|| format!("cannot record the batch's month {month}"))?;
        }
        insert::rows(&mut tx, id, &batch.rows).await?;
        let replaced = sqlx::query_scalar!(
            r#"SELECT DISTINCT earlier.id AS "id!"
               FROM import_batch earlier
               JOIN batch_month covered ON covered.batch_id = earlier.id
               WHERE earlier.source = ? AND earlier.scope = ? AND earlier.id < ?
                 AND covered.month IN (SELECT month FROM batch_month WHERE batch_id = ?)
               ORDER BY earlier.id"#,
            source,
            scope,
            id,
            id
        )
        .fetch_all(&mut *tx)
        .await
        .context("cannot find the batches replaced")?;
        tx.commit().await.context("cannot finish the import")?;
        Ok(BatchReceipt {
            id: BatchId(id),
            months: months.into_iter().collect(),
            rows: batch.rows.len(),
            replaced: replaced.into_iter().map(BatchId).collect(),
        })
    }

    pub(super) async fn read_batches(&self) -> Result<Vec<BatchSummary>> {
        let batches = sqlx::query!(
            "SELECT id, source, scope, file, sheet, row_count, created_by, created_at
             FROM import_batch ORDER BY id"
        )
        .fetch_all(&self.pool)
        .await
        .context("cannot read the batches")?;
        let covered =
            sqlx::query!("SELECT batch_id, month FROM batch_month ORDER BY batch_id, month")
                .fetch_all(&self.pool)
                .await
                .context("cannot read the batches' months")?;
        let mut months: BTreeMap<i64, Vec<Month>> = BTreeMap::new();
        for row in covered {
            months
                .entry(row.batch_id)
                .or_default()
                .push(parse("month", &row.month)?);
        }
        let mut summaries = Vec::with_capacity(batches.len());
        for row in batches {
            summaries.push(BatchSummary {
                id: BatchId(row.id),
                source: row.source.parse::<Source>()?,
                scope: Some(row.scope).filter(|scope| !scope.is_empty()),
                file: row.file,
                sheet: row.sheet,
                rows: usize::try_from(row.row_count).context("negative row count")?,
                months: months.remove(&row.id).unwrap_or_default(),
                replaced_by: Vec::new(),
                created_by: row.created_by,
                created_at: parse("time", &row.created_at)?,
            });
        }
        mark_replacements(&mut summaries);
        Ok(summaries)
    }
}

/// Fills in, for each batch month, the next batch of the same source and scope
/// that covers it. Expects the batches oldest first.
fn mark_replacements(batches: &mut [BatchSummary]) {
    let mut latest: BTreeMap<(Source, Option<String>, Month), usize> = BTreeMap::new();
    for index in (0..batches.len()).rev() {
        let Some(batch) = batches.get(index) else {
            continue;
        };
        let (source, scope, months) = (batch.source, batch.scope.clone(), batch.months.clone());
        let mut replaced_by = Vec::new();
        for month in months {
            let key = (source, scope.clone(), month);
            if let Some(later) = latest.get(&key).and_then(|&later| batches.get(later)) {
                replaced_by.push((month, later.id));
            }
            latest.insert(key, index);
        }
        if let Some(batch) = batches.get_mut(index) {
            batch.replaced_by = replaced_by;
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use jiff::civil::date;
    use rust_decimal::Decimal;
    use soda_core::{Contractor, Period, SupplierId, SupplierName, Tonnes};

    use super::super::test_support::{batch, month, purchase, sale, store, within};
    use crate::{BatchId, BatchRows, NewArticleTonnes, Repository, Source, StoreError};

    /// A batch as listed: id, source, rows and the months replaced.
    type Listed = (BatchId, Source, usize, Vec<(String, BatchId)>);

    fn purchases(months: &[&str]) -> Result<BatchRows> {
        months
            .iter()
            .map(|m| purchase(m, "Acme", "200001", ("EUR", "10"), "10"))
            .collect::<Result<Vec<_>>>()
            .map(BatchRows::Purchases)
    }

    fn tonnes(supplier: &str) -> Result<BatchRows> {
        Ok(BatchRows::ArticleTonnes {
            supplier: SupplierId::new(SupplierName::new(supplier)?, Contractor::new("Retail AG")?),
            rows: vec![NewArticleTonnes {
                sheet_row: 6,
                period: Period::new(date(2026, 1, 1), date(2026, 2, 28))?,
                article: "1".to_owned(),
                name: Some("Dry food".to_owned()),
                nominal_grams: Decimal::from(500),
                quantity: Decimal::from(2_000),
                tonnes: Tonnes::new(Decimal::ONE),
            }],
        })
    }

    #[tokio::test]
    async fn test_record_batch_reports_months_and_rows() -> Result<()> {
        within(async {
            let store = store().await?;
            let receipt = store
                .record_batch(&batch(purchases(&["2026-02", "2026-01", "2026-02"])?))
                .await?;
            assert_eq!(receipt.months, vec![month("2026-01")?, month("2026-02")?]);
            assert_eq!(receipt.rows, 3);
            assert_eq!(receipt.replaced, Vec::new());
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_a_later_batch_replaces_the_months_it_covers() -> Result<()> {
        within(async {
            let store = store().await?;
            let first = store
                .record_batch(&batch(purchases(&["2026-01", "2026-02"])?))
                .await?;
            let sales = BatchRows::Sales {
                autoship: false,
                rows: vec![sale("2026-02", "30", "DE", "5")?],
            };
            store.record_batch(&batch(sales)).await?;
            let second = store
                .record_batch(&batch(purchases(&["2026-02", "2026-03"])?))
                .await?;
            assert_eq!(second.replaced, vec![first.id]);
            let listed = store.batches().await?;
            let summary: Vec<Listed> = listed
                .iter()
                .map(|b| {
                    let replaced = b
                        .replaced_by
                        .iter()
                        .map(|(m, id)| (m.to_string(), *id))
                        .collect();
                    (b.id, b.source, b.rows, replaced)
                })
                .collect();
            assert_eq!(
                summary,
                vec![
                    (
                        first.id,
                        Source::Purchases,
                        2,
                        vec![("2026-02".to_owned(), second.id)]
                    ),
                    (BatchId(first.id.get() + 1), Source::Sales, 1, Vec::new()),
                    (second.id, Source::Purchases, 2, Vec::new()),
                ]
            );
            let first_listed = listed.first().ok_or_else(|| anyhow::anyhow!("no batch"))?;
            assert_eq!(
                (first_listed.file.as_str(), first_listed.sheet.as_str()),
                ("export.xlsx", "Data")
            );
            assert_eq!(first_listed.created_by, "tester");
            assert_eq!(first_listed.created_at, jiff::Timestamp::UNIX_EPOCH);
            assert_eq!(first_listed.scope, None);
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_article_tonnes_replace_only_the_same_supplier() -> Result<()> {
        within(async {
            let store = store().await?;
            let acme = store.record_batch(&batch(tonnes("Acme")?)).await?;
            let other = store.record_batch(&batch(tonnes("Other")?)).await?;
            assert_eq!(other.replaced, Vec::new());
            let again = store.record_batch(&batch(tonnes("Acme")?)).await?;
            assert_eq!(again.replaced, vec![acme.id]);
            assert_eq!(again.months, vec![month("2026-01")?, month("2026-02")?]);
            let scopes: Vec<Option<String>> = store
                .batches()
                .await?
                .into_iter()
                .map(|b| b.scope)
                .collect();
            assert_eq!(
                scopes,
                [
                    Some("Acme-Retail AG"),
                    Some("Other-Retail AG"),
                    Some("Acme-Retail AG")
                ]
                .map(|s| s.map(str::to_owned))
            );
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_an_empty_batch_is_refused() -> Result<()> {
        within(async {
            let store = store().await?;
            match store
                .record_batch(&batch(BatchRows::Purchases(Vec::new())))
                .await
            {
                Err(error) => assert_eq!(
                    error.downcast_ref::<StoreError>(),
                    Some(&StoreError::EmptyBatch)
                ),
                Ok(receipt) => bail!("expected a refusal, got {receipt:?}"),
            }
            assert_eq!(store.batches().await?, Vec::new());
            Ok(())
        })
        .await
    }
}
