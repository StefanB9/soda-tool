//! Reading the current exchange rates.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use soda_core::{Currency, Month, RateStatus};

use super::{SqliteStore, decimal, parse};
use crate::{BatchId, Clock, StoredRate};

impl<C: Clock> SqliteStore<C> {
    pub(super) async fn read_rates(&self, first: Month, last: Month) -> Result<Vec<StoredRate>> {
        let (first, last) = (first.to_string(), last.to_string());
        let rows = sqlx::query!(
            "SELECT batch_id, month, currency, rate, status FROM fx_rate
             WHERE month BETWEEN ? AND ? ORDER BY batch_id, id",
            first,
            last
        )
        .fetch_all(&self.pool)
        .await
        .context("cannot read the rates")?;
        let mut current: BTreeMap<(Month, &'static str), StoredRate> = BTreeMap::new();
        for row in rows {
            let rate = StoredRate {
                month: parse("month", &row.month)?,
                currency: Currency::from_code(&row.currency)?,
                rate: decimal("rate", &row.rate)?,
                status: parse::<RateStatus>("rate status", &row.status)?,
                batch: BatchId(row.batch_id),
            };
            let key = (rate.month, rate.currency.code());
            // Batches come oldest first: a later rate wins, except that a
            // provisional rate never replaces a final one.
            let keep_old = current.get(&key).is_some_and(|old| {
                old.status == RateStatus::Final && rate.status == RateStatus::Provisional
            });
            if !keep_old {
                current.insert(key, rate);
            }
        }
        Ok(current.into_values().collect())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use soda_core::{Currency, RateStatus};

    use super::super::test_support::{batch, dec, month, store, within};
    use crate::{BatchRows, NewRate, Repository};

    fn rate(month_text: &str, code: &str, rate: &str, status: RateStatus) -> Result<NewRate> {
        Ok(NewRate {
            sheet_row: 4,
            month: month(month_text)?,
            currency: Currency::from_code(code)?,
            rate: dec(rate)?,
            status,
        })
    }

    #[tokio::test]
    async fn test_rates_prefer_final_and_then_the_latest() -> Result<()> {
        within(async {
            let store = store().await?;
            let (p, f) = (RateStatus::Provisional, RateStatus::Final);
            let first = store
                .record_batch(&batch(BatchRows::Rates(vec![
                    rate("2026-01", "USD", "1.10", f)?,
                    rate("2026-02", "USD", "1.20", p)?,
                    rate("2026-02", "GBP", "0.85", p)?,
                ])))
                .await?;
            let second = store
                .record_batch(&batch(BatchRows::Rates(vec![
                    rate("2026-01", "USD", "1.11", p)?,
                    rate("2026-02", "USD", "1.21", f)?,
                    rate("2026-03", "USD", "1.30", p)?,
                ])))
                .await?;
            let current = store.rates(month("2026-01")?, month("2026-02")?).await?;
            let summary: Vec<(String, &str, String, RateStatus, i64)> = current
                .iter()
                .map(|r| {
                    (
                        r.month.to_string(),
                        r.currency.code(),
                        r.rate.to_string(),
                        r.status,
                        r.batch.get(),
                    )
                })
                .collect();
            assert_eq!(
                summary,
                vec![
                    (
                        "2026-01".to_owned(),
                        "USD",
                        "1.10".to_owned(),
                        f,
                        first.id.get()
                    ),
                    (
                        "2026-02".to_owned(),
                        "GBP",
                        "0.85".to_owned(),
                        p,
                        first.id.get()
                    ),
                    (
                        "2026-02".to_owned(),
                        "USD",
                        "1.21".to_owned(),
                        f,
                        second.id.get()
                    ),
                ]
            );
            Ok(())
        })
        .await
    }
}
