//! Property: whatever the import order, the current figures are the latest
//! batch per month.

use std::collections::BTreeMap;

use anyhow::Result;
use proptest::prelude::*;
use soda_core::{BaseKind, Measure};

use super::{currency, q1, scope, with_contractors};
use crate::{
    BaseSource, BatchRows, Repository,
    sqlite::test_support::{batch, purchase},
};

/// Month and amount pairs.
type Amounts = Vec<(String, String)>;

/// Records `batches` (each: months 1–3 with an amount) in order, and
/// returns the base per month next to the latest batch's amount per month.
fn compare(batches: &[Vec<(u8, u16)>]) -> Result<(Amounts, Amounts)> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?;
    runtime.block_on(async {
        let store = with_contractors().await?;
        let mut latest: BTreeMap<String, u16> = BTreeMap::new();
        for rows in batches {
            let mut by_month: BTreeMap<String, u16> = BTreeMap::new();
            for (month, amount) in rows {
                *by_month.entry(format!("2026-{month:02}")).or_default() += amount;
            }
            let new_rows = rows
                .iter()
                .map(|(month, amount)| {
                    let (month, amount) = (format!("2026-{month:02}"), amount.to_string());
                    purchase(&month, "Acme", "200001", ("EUR", &amount), &amount)
                })
                .collect::<Result<Vec<_>>>()?;
            store
                .record_batch(&batch(BatchRows::Purchases(new_rows)))
                .await?;
            latest.extend(by_month);
        }
        let report = store
            .base_series(
                &scope(BaseKind::Purchases)?,
                Measure::Value,
                q1()?,
                currency("EUR")?,
                BaseSource::Imported,
            )
            .await?;
        let base = super::values(&report)
            .into_iter()
            .map(|(start, value)| (start.get(..7).unwrap_or_default().to_owned(), value))
            .collect();
        let expected = latest
            .into_iter()
            .map(|(month, amount)| (month, amount.to_string()))
            .collect();
        Ok((base, expected))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_current_figures_equal_the_latest_batch_per_month(
        batches in prop::collection::vec(prop::collection::vec((1u8..=3, 0u16..1_000), 1..5), 1..5)
    ) {
        let (base, expected) = compare(&batches).map_err(|error| TestCaseError::fail(format!("{error:#}")))?;
        prop_assert_eq!(base, expected);
    }
}
