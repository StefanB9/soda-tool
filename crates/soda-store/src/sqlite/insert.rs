//! Inserting a batch's rows, one statement per row inside the import's
//! transaction.

use anyhow::{Context, Result};
use soda_core::Month;
use sqlx::{Sqlite, Transaction};

use crate::{BatchRows, NewArticleTonnes, NewCorrection, NewPurchase, NewRate, NewSale};

type Tx<'a, 'c> = &'a mut Transaction<'c, Sqlite>;

/// Stores every row of `rows` under batch `batch`.
pub(super) async fn rows(tx: Tx<'_, '_>, batch: i64, rows: &BatchRows) -> Result<()> {
    match rows {
        BatchRows::Purchases(rows) => purchases(tx, batch, rows).await,
        BatchRows::Corrections(rows) => corrections(tx, batch, rows).await,
        BatchRows::Sales { rows, .. } => sales(tx, batch, rows).await,
        BatchRows::ArticleTonnes { rows, .. } => article_tonnes(tx, batch, rows).await,
        BatchRows::Rates(rows) => rates(tx, batch, rows).await,
    }
}

async fn purchases(tx: Tx<'_, '_>, batch: i64, rows: &[NewPurchase]) -> Result<()> {
    for row in rows {
        let (sheet_row, month) = (index(row.sheet_row)?, row.month.to_string());
        let (currency, document, local) = (
            row.document.currency().code(),
            row.document.amount().to_string(),
            row.local_eur.to_string(),
        );
        let (company, vendor, supplier, org) = (
            row.company_code.as_str(),
            row.vendor.as_str(),
            row.supplier.as_str(),
            row.purchasing_org.as_str(),
        );
        sqlx::query!(
            "INSERT INTO purchase_row (batch_id, sheet_row, month, company_code, vendor,
                 vendor_name, supplier, manufacturer, purchasing_org, document_currency,
                 document_amount, local_amount)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            batch,
            sheet_row,
            month,
            company,
            vendor,
            row.vendor_name,
            supplier,
            row.manufacturer,
            org,
            currency,
            document,
            local
        )
        .execute(&mut **tx)
        .await
        .with_context(|| format!("cannot store purchase row {}", row.sheet_row))?;
    }
    Ok(())
}

async fn corrections(tx: Tx<'_, '_>, batch: i64, rows: &[NewCorrection]) -> Result<()> {
    for row in rows {
        let (sheet_row, month) = (index(row.sheet_row)?, row.month.to_string());
        let (currency, document, local) = (
            row.document.currency().code(),
            row.document.amount().to_string(),
            row.local_eur.to_string(),
        );
        let (company, vendor) = (row.company_code.as_str(), row.vendor.as_str());
        sqlx::query!(
            "INSERT INTO correction_row (batch_id, sheet_row, month, company_code, vendor,
                 document_currency, document_amount, local_amount, category, account,
                 document_number, text)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            batch,
            sheet_row,
            month,
            company,
            vendor,
            currency,
            document,
            local,
            row.category,
            row.account,
            row.document_number,
            row.text
        )
        .execute(&mut **tx)
        .await
        .with_context(|| format!("cannot store correction row {}", row.sheet_row))?;
    }
    Ok(())
}

async fn sales(tx: Tx<'_, '_>, batch: i64, rows: &[NewSale]) -> Result<()> {
    for row in rows {
        let (sheet_row, month) = (index(row.sheet_row)?, row.month.to_string());
        let (main_supplier, country) = (row.main_supplier.as_str(), row.country.code());
        let net = row.net_sales_eur.to_string();
        let weight = row.weight_kg.map(|weight| weight.to_string());
        sqlx::query!(
            "INSERT INTO sales_row (batch_id, sheet_row, month, main_supplier,
                 main_supplier_name, country, net_sales, weight_kg)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            batch,
            sheet_row,
            month,
            main_supplier,
            row.main_supplier_name,
            country,
            net,
            weight
        )
        .execute(&mut **tx)
        .await
        .with_context(|| format!("cannot store sales row {}", row.sheet_row))?;
    }
    Ok(())
}

async fn article_tonnes(tx: Tx<'_, '_>, batch: i64, rows: &[NewArticleTonnes]) -> Result<()> {
    for row in rows {
        let sheet_row = index(row.sheet_row)?;
        let month = Month::containing(row.period.start()).to_string();
        let (start, end) = (row.period.start().to_string(), row.period.end().to_string());
        let (grams, quantity, tonnes) = (
            row.nominal_grams.to_string(),
            row.quantity.to_string(),
            row.tonnes.value().to_string(),
        );
        sqlx::query!(
            "INSERT INTO article_tonnes_row (batch_id, sheet_row, month, period_start,
                 period_end, article, name, nominal_grams, quantity, tonnes)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            batch,
            sheet_row,
            month,
            start,
            end,
            row.article,
            row.name,
            grams,
            quantity,
            tonnes
        )
        .execute(&mut **tx)
        .await
        .with_context(|| format!("cannot store article row {}", row.sheet_row))?;
    }
    Ok(())
}

async fn rates(tx: Tx<'_, '_>, batch: i64, rows: &[NewRate]) -> Result<()> {
    for row in rows {
        let (sheet_row, month) = (index(row.sheet_row)?, row.month.to_string());
        let (currency, rate, status) = (
            row.currency.code(),
            row.rate.to_string(),
            row.status.as_str(),
        );
        sqlx::query!(
            "INSERT INTO fx_rate (batch_id, sheet_row, month, currency, rate, status)
             VALUES (?, ?, ?, ?, ?, ?)",
            batch,
            sheet_row,
            month,
            currency,
            rate,
            status
        )
        .execute(&mut **tx)
        .await
        .with_context(|| format!("cannot store rate row {}", row.sheet_row))?;
    }
    Ok(())
}

fn index(sheet_row: usize) -> Result<i64> {
    i64::try_from(sheet_row).context("sheet row out of range")
}
