//! The rows a batch carries, one type per source.

use rust_decimal::Decimal;
use soda_core::{
    CompanyCode, Country, Currency, MainSupplierId, Money, Month, Period, PurchasingOrg,
    RateStatus, SupplierName, Tonnes, VendorNo,
};

/// One month of BI purchase volume for one vendor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPurchase {
    /// The sheet row, as Excel counts.
    pub sheet_row: usize,
    /// The posting month.
    pub month: Month,
    /// The company code booking it; leads to the contractor.
    pub company_code: CompanyCode,
    /// The SAP vendor.
    pub vendor: VendorNo,
    /// The vendor's name, if exported.
    pub vendor_name: Option<String>,
    /// Supplier (manual).
    pub supplier: SupplierName,
    /// The manufacturer, if exported.
    pub manufacturer: Option<String>,
    /// The purchasing organisation.
    pub purchasing_org: PurchasingOrg,
    /// The amount in the invoice's currency.
    pub document: Money,
    /// The amount in euros.
    pub local_eur: Decimal,
}

/// One SAP correction line to the purchase volume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCorrection {
    /// The sheet row, as Excel counts.
    pub sheet_row: usize,
    /// The posting month.
    pub month: Month,
    /// The company code booking it.
    pub company_code: CompanyCode,
    /// The SAP vendor; leads to the supplier through purchase rows.
    pub vendor: VendorNo,
    /// The amount in the document's currency.
    pub document: Money,
    /// The amount in euros.
    pub local_eur: Decimal,
    /// The correction category.
    pub category: String,
    /// The G/L account, if exported.
    pub account: Option<String>,
    /// The SAP document number, if exported.
    pub document_number: Option<String>,
    /// The line text, if exported.
    pub text: Option<String>,
}

/// One month of net sales for a main supplier and country.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSale {
    /// The sheet row, as Excel counts.
    pub sheet_row: usize,
    /// The order month.
    pub month: Month,
    /// The main supplier; the mapping leads to the supplier.
    pub main_supplier: MainSupplierId,
    /// The main supplier's name, if exported.
    pub main_supplier_name: Option<String>,
    /// The customer's country.
    pub country: Country,
    /// Net sales in euros.
    pub net_sales_eur: Decimal,
    /// The weight sold, if exported.
    pub weight_kg: Option<Decimal>,
}

/// Tonnes of one article sold over a date range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewArticleTonnes {
    /// The sheet row, as Excel counts.
    pub sheet_row: usize,
    /// The days the quantity was sold in.
    pub period: Period,
    /// The article number.
    pub article: String,
    /// The article's name, if exported.
    pub name: Option<String>,
    /// The nominal weight of one piece in grams.
    pub nominal_grams: Decimal,
    /// The pieces sold.
    pub quantity: Decimal,
    /// Quantity × nominal weight.
    pub tonnes: Tonnes,
}

/// One month's rate of a currency, in units per euro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRate {
    /// The sheet row, as Excel counts.
    pub sheet_row: usize,
    /// The month the rate applies to.
    pub month: Month,
    /// The foreign currency.
    pub currency: Currency,
    /// Units per euro.
    pub rate: Decimal,
    /// Provisional or final.
    pub status: RateStatus,
}
