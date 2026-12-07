//! The current rows: those no later batch of the same source and scope
//! replaced. Each query filters on the same condition:
//!
//! ```sql
//! NOT EXISTS (SELECT 1 FROM batch_month m JOIN import_batch later ON later.id = m.batch_id
//!             WHERE later.source = b.source AND later.scope = b.scope
//!               AND later.id > b.id AND m.month = r.month)
//! ```

use anyhow::{Context, Result};
use jiff::civil::Date;
use rust_decimal::Decimal;
use soda_core::{Month, Period};

use super::{SqliteStore, decimal, parse};
use crate::{BatchId, Clock, Origin, Source};

/// A current purchase row of one supplier.
pub(super) struct PurchaseLine {
    pub(super) origin: Origin,
    pub(super) month: Month,
    pub(super) company_code: String,
    pub(super) vendor: String,
    pub(super) document_currency: String,
    pub(super) document_amount: Decimal,
    pub(super) local_amount: Decimal,
}

/// A current correction row.
pub(super) struct CorrectionLine {
    pub(super) origin: Origin,
    pub(super) month: Month,
    pub(super) company_code: String,
    pub(super) vendor: String,
    pub(super) document_currency: String,
    pub(super) document_amount: Decimal,
    pub(super) local_amount: Decimal,
}

/// A current sales row.
pub(super) struct SalesLine {
    pub(super) origin: Origin,
    pub(super) month: Month,
    pub(super) main_supplier: String,
    pub(super) country: String,
    pub(super) net_sales: Decimal,
}

/// A current article row of one supplier.
pub(super) struct TonnesLine {
    pub(super) origin: Origin,
    pub(super) period: Period,
    pub(super) tonnes: Decimal,
}

/// Which supplier a company code and vendor were bought from.
pub(super) struct VendorSupplier {
    pub(super) company_code: String,
    pub(super) vendor: String,
    pub(super) supplier: String,
}

fn origin(source: Source, batch: i64, sheet_row: i64) -> Result<Origin> {
    Ok(Origin::Row {
        source,
        batch: BatchId(batch),
        sheet_row: usize::try_from(sheet_row).context("negative sheet row")?,
    })
}

impl<C: Clock> SqliteStore<C> {
    pub(super) async fn current_purchases(
        &self,
        supplier: &str,
        first: Month,
        last: Month,
    ) -> Result<Vec<PurchaseLine>> {
        let (first, last) = (first.to_string(), last.to_string());
        let rows = sqlx::query!(
            "SELECT r.batch_id, r.sheet_row, r.month, r.company_code, r.vendor,
                 r.document_currency, r.document_amount, r.local_amount
             FROM purchase_row r JOIN import_batch b ON b.id = r.batch_id
             WHERE r.supplier = ? AND r.month BETWEEN ? AND ?
               AND NOT EXISTS (SELECT 1 FROM batch_month m JOIN import_batch later ON later.id = \
             m.batch_id
                   WHERE later.source = b.source AND later.scope = b.scope
                     AND later.id > b.id AND m.month = r.month)
             ORDER BY r.month, r.id",
            supplier,
            first,
            last
        )
        .fetch_all(&self.pool)
        .await
        .context("cannot read the current purchases")?;
        rows.into_iter()
            .map(|row| {
                Ok(PurchaseLine {
                    origin: origin(Source::Purchases, row.batch_id, row.sheet_row)?,
                    month: parse("month", &row.month)?,
                    company_code: row.company_code,
                    vendor: row.vendor,
                    document_currency: row.document_currency,
                    document_amount: decimal("document amount", &row.document_amount)?,
                    local_amount: decimal("local amount", &row.local_amount)?,
                })
            })
            .collect()
    }

    /// The suppliers each company code and vendor were bought from in any
    /// current purchase row; corrections find their supplier this way.
    pub(super) async fn vendor_suppliers(&self) -> Result<Vec<VendorSupplier>> {
        let rows = sqlx::query!(
            "SELECT DISTINCT r.company_code, r.vendor, r.supplier
             FROM purchase_row r JOIN import_batch b ON b.id = r.batch_id
             WHERE NOT EXISTS (SELECT 1 FROM batch_month m JOIN import_batch later ON later.id = \
             m.batch_id
                   WHERE later.source = b.source AND later.scope = b.scope
                     AND later.id > b.id AND m.month = r.month)"
        )
        .fetch_all(&self.pool)
        .await
        .context("cannot read the vendors' suppliers")?;
        Ok(rows
            .into_iter()
            .map(|row| VendorSupplier {
                company_code: row.company_code,
                vendor: row.vendor,
                supplier: row.supplier,
            })
            .collect())
    }

    pub(super) async fn current_corrections(
        &self,
        first: Month,
        last: Month,
    ) -> Result<Vec<CorrectionLine>> {
        let (first, last) = (first.to_string(), last.to_string());
        let rows = sqlx::query!(
            "SELECT r.batch_id, r.sheet_row, r.month, r.company_code, r.vendor,
                 r.document_currency, r.document_amount, r.local_amount
             FROM correction_row r JOIN import_batch b ON b.id = r.batch_id
             WHERE r.month BETWEEN ? AND ?
               AND NOT EXISTS (SELECT 1 FROM batch_month m JOIN import_batch later ON later.id = \
             m.batch_id
                   WHERE later.source = b.source AND later.scope = b.scope
                     AND later.id > b.id AND m.month = r.month)
             ORDER BY r.month, r.id",
            first,
            last
        )
        .fetch_all(&self.pool)
        .await
        .context("cannot read the current corrections")?;
        rows.into_iter()
            .map(|row| {
                Ok(CorrectionLine {
                    origin: origin(Source::Corrections, row.batch_id, row.sheet_row)?,
                    month: parse("month", &row.month)?,
                    company_code: row.company_code,
                    vendor: row.vendor,
                    document_currency: row.document_currency,
                    document_amount: decimal("document amount", &row.document_amount)?,
                    local_amount: decimal("local amount", &row.local_amount)?,
                })
            })
            .collect()
    }

    pub(super) async fn current_sales(
        &self,
        source: Source,
        first: Month,
        last: Month,
    ) -> Result<Vec<SalesLine>> {
        let (name, first, last) = (source.as_str(), first.to_string(), last.to_string());
        let rows = sqlx::query!(
            "SELECT r.batch_id, r.sheet_row, r.month, r.main_supplier, r.country, r.net_sales
             FROM sales_row r JOIN import_batch b ON b.id = r.batch_id
             WHERE b.source = ? AND r.month BETWEEN ? AND ?
               AND NOT EXISTS (SELECT 1 FROM batch_month m JOIN import_batch later ON later.id = \
             m.batch_id
                   WHERE later.source = b.source AND later.scope = b.scope
                     AND later.id > b.id AND m.month = r.month)
             ORDER BY r.month, r.id",
            name,
            first,
            last
        )
        .fetch_all(&self.pool)
        .await
        .context("cannot read the current sales")?;
        rows.into_iter()
            .map(|row| {
                Ok(SalesLine {
                    origin: origin(source, row.batch_id, row.sheet_row)?,
                    month: parse("month", &row.month)?,
                    main_supplier: row.main_supplier,
                    country: row.country,
                    net_sales: decimal("net sales", &row.net_sales)?,
                })
            })
            .collect()
    }

    /// The current article rows of a supplier whose ranges overlap `period`.
    pub(super) async fn current_tonnes(
        &self,
        scope: &str,
        period: Period,
    ) -> Result<Vec<TonnesLine>> {
        let (start, end) = (period.start().to_string(), period.end().to_string());
        let rows = sqlx::query!(
            "SELECT r.batch_id, r.sheet_row, r.period_start, r.period_end, r.tonnes
             FROM article_tonnes_row r JOIN import_batch b ON b.id = r.batch_id
             WHERE b.scope = ? AND r.period_start <= ? AND r.period_end >= ?
               AND NOT EXISTS (SELECT 1 FROM batch_month m JOIN import_batch later ON later.id = \
             m.batch_id
                   WHERE later.source = b.source AND later.scope = b.scope
                     AND later.id > b.id AND m.month = r.month)
             ORDER BY r.period_start, r.id",
            scope,
            end,
            start
        )
        .fetch_all(&self.pool)
        .await
        .context("cannot read the current article tonnes")?;
        rows.into_iter()
            .map(|row| {
                Ok(TonnesLine {
                    origin: origin(Source::ArticleTonnes, row.batch_id, row.sheet_row)?,
                    period: Period::new(
                        parse::<Date>("date", &row.period_start)?,
                        parse::<Date>("date", &row.period_end)?,
                    )?,
                    tonnes: decimal("tonnes", &row.tonnes)?,
                })
            })
            .collect()
    }
}
