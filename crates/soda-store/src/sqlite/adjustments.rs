//! Adjustments to imported bases: superseded, never updated.

use anyhow::{Context, Result};
use soda_core::{Contractor, Currency, Money, SupplierId, SupplierName, VendorNo};

use super::{SqliteStore, decimal, parse};
use crate::{
    Adjustment, AdjustmentId, Clock, NewAdjustment, StoreError,
    manual::{base_kind, base_name},
};

impl<C: Clock> SqliteStore<C> {
    pub(super) async fn write_adjustment(
        &self,
        adjustment: &NewAdjustment,
        replaces: Option<AdjustmentId>,
    ) -> Result<AdjustmentId> {
        let (by, at) = self.stamp();
        let (supplier, contractor) = (
            adjustment.supplier.name().as_str(),
            adjustment.supplier.contractor().as_str(),
        );
        let base = base_name(adjustment.base);
        let vendor = adjustment.vendor.as_ref().map(VendorNo::as_str);
        let month = adjustment.month.to_string();
        let (amount, currency) = (
            adjustment.amount.amount().to_string(),
            adjustment.amount.currency().code(),
        );
        let mut tx = self
            .pool
            .begin()
            .await
            .context("cannot start the adjustment")?;
        let id = sqlx::query_scalar!(
            "INSERT INTO adjustment (supplier, contractor, base, vendor, month, amount, currency,
                 note, created_by, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS \"id!\"",
            supplier,
            contractor,
            base,
            vendor,
            month,
            amount,
            currency,
            adjustment.note,
            by,
            at
        )
        .fetch_one(&mut *tx)
        .await
        .context("cannot store the adjustment")?;
        if let Some(old) = replaces {
            let superseded = sqlx::query!(
                "UPDATE adjustment SET superseded_by = ? WHERE id = ? AND superseded_by IS NULL",
                id,
                old.0
            )
            .execute(&mut *tx)
            .await
            .with_context(|| format!("cannot supersede adjustment {old}"))?;
            if superseded.rows_affected() == 0 {
                return Err(StoreError::UnknownAdjustment(old.0).into());
            }
        }
        tx.commit().await.context("cannot finish the adjustment")?;
        Ok(AdjustmentId(id))
    }

    pub(super) async fn read_adjustments(&self, supplier: &SupplierId) -> Result<Vec<Adjustment>> {
        let (name, contractor) = (supplier.name().as_str(), supplier.contractor().as_str());
        let rows = sqlx::query!(
            "SELECT id, supplier, contractor, base, vendor, month, amount, currency, note,
                 created_by, created_at
             FROM adjustment
             WHERE supplier = ? AND contractor = ? AND superseded_by IS NULL
             ORDER BY month, id",
            name,
            contractor
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| format!("cannot read the adjustments of {supplier}"))?;
        rows.into_iter()
            .map(|row| {
                Ok(Adjustment {
                    id: AdjustmentId(row.id),
                    adjustment: NewAdjustment {
                        supplier: SupplierId::new(
                            SupplierName::new(&row.supplier)?,
                            Contractor::new(&row.contractor)?,
                        ),
                        base: base_kind(&row.base).ok_or_else(|| StoreError::Corrupt {
                            what: "base",
                            value: row.base.clone(),
                        })?,
                        vendor: row.vendor.map(VendorNo::new).transpose()?,
                        month: parse("month", &row.month)?,
                        amount: Money::new(
                            decimal("adjustment amount", &row.amount)?,
                            Currency::from_code(&row.currency)?,
                        ),
                        note: row.note,
                    },
                    created_by: row.created_by,
                    created_at: parse("time", &row.created_at)?,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use soda_core::{BaseKind, Contractor, Currency, Money, SupplierId, SupplierName, VendorNo};

    use super::super::test_support::{dec, month, store, within};
    use crate::{AdjustmentId, NewAdjustment, Repository, StoreError};

    fn acme() -> Result<SupplierId> {
        Ok(SupplierId::new(
            SupplierName::new("Acme")?,
            Contractor::new("Retail AG")?,
        ))
    }

    fn adjustment(amount: &str) -> Result<NewAdjustment> {
        Ok(NewAdjustment {
            supplier: acme()?,
            base: BaseKind::Purchases,
            vendor: Some(VendorNo::new("200001")?),
            month: month("2026-02")?,
            amount: Money::new(dec(amount)?, Currency::from_code("EUR")?),
            note: "missing credit note".to_owned(),
        })
    }

    #[tokio::test]
    async fn test_an_adjustment_replaces_the_one_it_names() -> Result<()> {
        within(async {
            let store = store().await?;
            let first = store.add_adjustment(&adjustment("10")?, None).await?;
            let other = store.add_adjustment(&adjustment("5")?, None).await?;
            let fixed = store
                .add_adjustment(&adjustment("12")?, Some(first))
                .await?;
            let current = store.adjustments(&acme()?).await?;
            let summary: Vec<(AdjustmentId, String)> = current
                .iter()
                .map(|a| (a.id, a.adjustment.amount.amount().to_string()))
                .collect();
            assert_eq!(
                summary,
                vec![(other, "5".to_owned()), (fixed, "12".to_owned())]
            );
            match store.add_adjustment(&adjustment("1")?, Some(first)).await {
                Err(error) => assert_eq!(
                    error.downcast_ref::<StoreError>(),
                    Some(&StoreError::UnknownAdjustment(first.get()))
                ),
                Ok(id) => bail!("a superseded adjustment was replaced again: {id}"),
            }
            Ok(())
        })
        .await
    }
}
