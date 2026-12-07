//! Helpers for store tests: an in-memory store, a fixed clock, a time limit.

use std::{future::Future, time::Duration};

use anyhow::{Context, Result};
use jiff::Timestamp;
use rust_decimal::Decimal;
use soda_core::{
    CompanyCode, Country, Currency, MainSupplierId, Money, Month, PurchasingOrg, SupplierName,
    VendorNo,
};

use super::SqliteStore;
use crate::{Actor, BatchRows, Clock, NewBatch, NewPurchase, NewSale};

/// Always the same moment.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FixedClock(pub(crate) Timestamp);

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.0
    }
}

pub(crate) fn clock() -> FixedClock {
    FixedClock(Timestamp::UNIX_EPOCH)
}

pub(crate) fn actor() -> Result<Actor> {
    Ok(Actor::new("tester")?)
}

/// A fresh, migrated in-memory store.
pub(crate) async fn store() -> Result<SqliteStore<FixedClock>> {
    SqliteStore::in_memory(clock(), actor()?).await
}

/// Fails a test that takes longer than ten seconds.
pub(crate) async fn within<T>(test: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(Duration::from_secs(10), test)
        .await
        .context("the test timed out")?
}

pub(crate) fn month(text: &str) -> Result<Month> {
    Ok(text.parse()?)
}

pub(crate) fn dec(text: &str) -> Result<Decimal> {
    Ok(text.parse()?)
}

/// A purchase row of `supplier` at company code 1000, vendor `vendor`.
pub(crate) fn purchase(
    month_text: &str,
    supplier: &str,
    vendor: &str,
    document: (&str, &str),
    local_eur: &str,
) -> Result<NewPurchase> {
    Ok(NewPurchase {
        sheet_row: 2,
        month: month(month_text)?,
        company_code: CompanyCode::new("1000")?,
        vendor: VendorNo::new(vendor)?,
        vendor_name: None,
        supplier: SupplierName::new(supplier)?,
        manufacturer: None,
        purchasing_org: PurchasingOrg::new("ORG1")?,
        document: Money::new(dec(document.1)?, Currency::from_code(document.0)?),
        local_eur: dec(local_eur)?,
    })
}

/// A sales row of `main_supplier` in `country`.
pub(crate) fn sale(
    month_text: &str,
    main_supplier: &str,
    country: &str,
    net: &str,
) -> Result<NewSale> {
    Ok(NewSale {
        sheet_row: 2,
        month: month(month_text)?,
        main_supplier: MainSupplierId::new(main_supplier)?,
        main_supplier_name: None,
        country: Country::from_code(country)?,
        net_sales_eur: dec(net)?,
        weight_kg: None,
    })
}

pub(crate) fn batch(rows: BatchRows) -> NewBatch {
    NewBatch {
        file: "export.xlsx".to_owned(),
        sheet: "Data".to_owned(),
        rows,
    }
}
