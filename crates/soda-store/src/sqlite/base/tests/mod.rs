//! Base series from stored rows.

use anyhow::{Result, bail};
use jiff::civil::date;
use rust_decimal::Decimal;
use soda_core::{
    BaseKind, CompanyCode, Contractor, Country, Currency, Filter, MainSupplierId, Measure, Money,
    Owner, Period, ProductGroup, PurchasingOrg, Scope, SupplierId, SupplierName, Tonnes, VendorNo,
};

use super::super::{
    SqliteStore,
    test_support::{FixedClock, batch, dec, month, purchase, sale, store, within},
};
use crate::{
    BaseReport, BaseSource, BatchRows, ContractorEntry, MappingEntry, NewAdjustment,
    NewArticleTonnes, NewCorrection, NewFigure, Reason, Repository, StoreError,
};

fn acme() -> Result<SupplierId> {
    Ok(SupplierId::new(
        SupplierName::new("Acme")?,
        Contractor::new("Retail AG")?,
    ))
}

fn currency(code: &str) -> Result<Currency> {
    Ok(Currency::from_code(code)?)
}

fn q1() -> Result<Period> {
    Ok(Period::new(date(2026, 1, 1), date(2026, 3, 31))?)
}

fn scope(base: BaseKind) -> Result<Scope> {
    Ok(Scope::new(acme()?, base, Filter::all(), Filter::all())?)
}

/// A store with contractors: 1000 → Retail AG (ORG1), 2000 → Retail SE (ORG2).
async fn with_contractors() -> Result<SqliteStore<FixedClock>> {
    let store = store().await?;
    for (code, name, org) in [("1000", "Retail AG", "ORG1"), ("2000", "Retail SE", "ORG2")] {
        store
            .set_contractor(&ContractorEntry {
                company_code: CompanyCode::new(code)?,
                contractor: Contractor::new(name)?,
                purchasing_org: PurchasingOrg::new(org)?,
            })
            .await?;
    }
    Ok(store)
}

/// The months and amounts of a value series.
fn values(report: &BaseReport) -> Vec<(String, String)> {
    report
        .series
        .buckets()
        .iter()
        .map(|b| {
            (
                b.period().start().to_string(),
                b.value().amount().normalize().to_string(),
            )
        })
        .collect()
}

fn reasons(report: &BaseReport) -> Vec<Reason> {
    report.unusable.iter().map(|u| u.reason.clone()).collect()
}

fn correction(month_text: &str, vendor: &str, eur: &str) -> Result<NewCorrection> {
    Ok(NewCorrection {
        sheet_row: 3,
        month: month(month_text)?,
        company_code: CompanyCode::new("1000")?,
        vendor: VendorNo::new(vendor)?,
        document: Money::new(dec(eur)?, currency("EUR")?),
        local_eur: dec(eur)?,
        category: "Einkaufsvolumen".to_owned(),
        account: None,
        document_number: None,
        text: None,
    })
}

mod import_order;
mod purchases;
mod sales;
