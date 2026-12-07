//! Bases from imported rows: purchases with corrections, sales, autoship
//! sales and article tonnes, each plus adjustments.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use rust_decimal::Decimal;
use soda_core::{
    BaseKind, CompanyCode, Country, Currency, Dimensions, MainSupplierId, Measure, Owner,
    PurchasingOrg, SupplierId, VendorNo,
};

use super::{Collector, Contractors, flow};
use crate::{Clock, Origin, Reason, Source, StoreError, sqlite::SqliteStore};

impl<C: Clock> SqliteStore<C> {
    pub(super) async fn collect_imported(
        &self,
        collector: &mut Collector<'_>,
        measure: Measure,
    ) -> Result<()> {
        let base = collector.scope.base();
        match (base, measure) {
            (BaseKind::Purchases, Measure::Value) => self.collect_purchases(collector).await?,
            (BaseKind::Sales, Measure::Value) => {
                self.collect_sales(collector, Source::Sales, false).await?;
            }
            (BaseKind::AutoshipSales, Measure::Value) => {
                self.collect_sales(collector, Source::Autoship, true)
                    .await?;
            }
            (BaseKind::Sales, Measure::Tonnes) => return self.collect_tonnes(collector).await,
            (BaseKind::Purchases | BaseKind::AutoshipSales, Measure::Tonnes) => {
                return Err(StoreError::NoTonnes(base).into());
            }
        }
        self.collect_adjustments(collector).await
    }

    async fn collect_purchases(&self, collector: &mut Collector<'_>) -> Result<()> {
        let contractors = Contractors::new(self.read_contractors().await?);
        let supplier = collector.scope.supplier().clone();
        let (first, last) = collector.months();
        for line in self
            .current_purchases(supplier.name().as_str(), first, last)
            .await?
        {
            let amount = purchase_amount(
                collector.currency,
                &line.document_currency,
                line.document_amount,
                line.local_amount,
            )?;
            counted_purchase(
                collector,
                &contractors,
                &supplier,
                (line.origin, line.month),
                (&line.company_code, &line.vendor),
                amount,
            )?;
        }
        let mut suppliers: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        for pair in self.vendor_suppliers().await? {
            suppliers
                .entry((pair.company_code, pair.vendor))
                .or_default()
                .insert(pair.supplier);
        }
        for line in self.current_corrections(first, last).await? {
            let key = (line.company_code.clone(), line.vendor.clone());
            // A correction whose vendor no purchase row names cannot be placed;
            // it is only reported where it may belong to this supplier.
            let Some(names) = suppliers.get(&key) else {
                continue;
            };
            if !names.contains(supplier.name().as_str()) {
                continue;
            }
            if names.len() > 1 {
                collector.leave_out(
                    line.origin,
                    Reason::AmbiguousVendor(VendorNo::new(&line.vendor)?),
                );
                continue;
            }
            let amount = purchase_amount(
                collector.currency,
                &line.document_currency,
                line.document_amount,
                line.local_amount,
            )?;
            counted_purchase(
                collector,
                &contractors,
                &supplier,
                (line.origin, line.month),
                (&line.company_code, &line.vendor),
                amount,
            )?;
        }
        Ok(())
    }

    async fn collect_sales(
        &self,
        collector: &mut Collector<'_>,
        source: Source,
        autoship: bool,
    ) -> Result<()> {
        let contractors = Contractors::new(self.read_contractors().await?);
        let mapping: BTreeMap<MainSupplierId, (String, Owner)> = self
            .read_mapping()
            .await?
            .into_iter()
            .map(|entry| {
                (
                    entry.main_supplier,
                    (entry.supplier.as_str().to_owned(), entry.owner),
                )
            })
            .collect();
        let supplier = collector.scope.supplier().clone();
        let (first, last) = collector.months();
        for line in self.current_sales(source, first, last).await? {
            let main = MainSupplierId::new(&line.main_supplier)?;
            let Some((name, owner)) = mapping.get(&main) else {
                collector.leave_out(line.origin, Reason::Unmapped(main));
                continue;
            };
            if name != supplier.name().as_str() {
                continue;
            }
            let contractor = match owner {
                Owner::Contractor(contractor) => contractor,
                Owner::PurchasingOrg(org) => match contractors.by_org(org.as_str()).as_slice() {
                    [contractor] => *contractor,
                    [] => {
                        collector.leave_out(
                            line.origin,
                            Reason::UnknownOrg(PurchasingOrg::new(org.as_str())?),
                        );
                        continue;
                    }
                    _ => {
                        collector.leave_out(
                            line.origin,
                            Reason::AmbiguousOrg(PurchasingOrg::new(org.as_str())?),
                        );
                        continue;
                    }
                },
            };
            if contractor != supplier.contractor() {
                continue;
            }
            let dimensions = Dimensions {
                supplier: &supplier,
                flow: soda_core::Flow::Sale { autoship },
                product_group: None,
                country: Some(Country::from_code(&line.country)?),
                vendor: None,
            };
            if !collector.scope.matches(&dimensions) {
                continue;
            }
            if collector.currency.code() == "EUR" {
                collector.add_month(line.origin, line.month, line.net_sales)?;
            } else {
                collector.leave_out(
                    line.origin,
                    Reason::OtherCurrency(Currency::from_code("EUR")?),
                );
            }
        }
        Ok(())
    }

    async fn collect_tonnes(&self, collector: &mut Collector<'_>) -> Result<()> {
        let supplier = collector.scope.supplier().clone();
        let dimensions = Dimensions {
            supplier: &supplier,
            flow: flow(BaseKind::Sales),
            product_group: None,
            country: None,
            vendor: None,
        };
        if !collector.scope.matches(&dimensions) {
            return Ok(());
        }
        for line in self
            .current_tonnes(&supplier.to_string(), collector.period())
            .await?
        {
            collector.add(line.origin, line.period, line.tonnes)?;
        }
        Ok(())
    }

    async fn collect_adjustments(&self, collector: &mut Collector<'_>) -> Result<()> {
        let supplier = collector.scope.supplier().clone();
        let (first, last) = collector.months();
        for adjustment in self.read_adjustments(&supplier).await? {
            let entered = &adjustment.adjustment;
            if entered.base != collector.scope.base()
                || entered.month < first
                || entered.month > last
            {
                continue;
            }
            let dimensions = Dimensions {
                supplier: &supplier,
                flow: flow(entered.base),
                product_group: None,
                country: None,
                vendor: entered.vendor.as_ref(),
            };
            if !collector.scope.matches(&dimensions) {
                continue;
            }
            let origin = Origin::Adjustment(adjustment.id);
            if entered.amount.currency() == collector.currency {
                collector.add_month(origin, entered.month, entered.amount.amount())?;
            } else {
                collector.leave_out(origin, Reason::OtherCurrency(entered.amount.currency()));
            }
        }
        Ok(())
    }
}

/// The amount of a purchase or correction in the base currency: the euro
/// amount for euro bases, the document amount in the document's currency.
fn purchase_amount(
    currency: Currency,
    document_currency: &str,
    document: Decimal,
    local: Decimal,
) -> Result<Result<Decimal, Reason>> {
    Ok(if currency.code() == "EUR" {
        Ok(local)
    } else if document_currency == currency.code() {
        Ok(document)
    } else {
        Err(Reason::OtherCurrency(Currency::from_code(
            document_currency,
        )?))
    })
}

/// Counts a purchase or correction row of the scope's supplier name, once its
/// company code leads to the scope's contractor and it passes the filters.
fn counted_purchase(
    collector: &mut Collector<'_>,
    contractors: &Contractors,
    supplier: &SupplierId,
    (origin, month): (Origin, soda_core::Month),
    (company_code, vendor): (&str, &str),
    amount: Result<Decimal, Reason>,
) -> Result<()> {
    let Some(contractor) = contractors.by_code(company_code) else {
        collector.leave_out(
            origin,
            Reason::UnknownCompanyCode(CompanyCode::new(company_code)?),
        );
        return Ok(());
    };
    if contractor != supplier.contractor() {
        return Ok(());
    }
    let vendor = VendorNo::new(vendor)?;
    let dimensions = Dimensions {
        supplier,
        flow: flow(BaseKind::Purchases),
        product_group: None,
        country: None,
        vendor: Some(&vendor),
    };
    if !collector.scope.matches(&dimensions) {
        return Ok(());
    }
    match amount {
        Ok(amount) => collector.add_month(origin, month, amount),
        Err(reason) => {
            collector.leave_out(origin, reason);
            Ok(())
        }
    }
}
