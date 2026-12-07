//! Purchases from the BI purchase cube: one row per vendor and month.

mod crosstab;
mod flat;

use rust_decimal::Decimal;
use soda_core::{CompanyCode, Currency, Month, PurchasingOrg, SupplierName, VendorNo};

use crate::{ImportError, Sheet, header::Column};

const YEAR: Column = Column::required("Calendar year", &[]);
const PERIOD: Column = Column::required("Posting period", &[]);
const COMPANY: Column = Column::required("Company code", &[]);
const VENDOR: Column = Column::required("Vendor", &[]);
const VENDOR_NAME: Column = Column::optional("Vendor Name", &[]);
const SUPPLIER: Column = Column::required("Supplier (manual)", &[]);
const MANUFACTURER: Column = Column::optional("Manufacturer (manual)", &[]);
const ORG: Column = Column::required("Purch. Org.", &["Purchase Organization"]);
const CURRENCY: Column = Column::required("Document foreign currency", &["Document currency"]);
const DOCUMENT: Column = Column::required("Amount in document currency", &["EKV doc curr"]);
const LOCAL: Column = Column::required(
    "Amount in local currency EUR",
    &["Amount in local currency", "EKV local (€) curr"],
);

const COLUMNS: [Column; 11] = [
    YEAR,
    PERIOD,
    COMPANY,
    VENDOR,
    VENDOR_NAME,
    SUPPLIER,
    MANUFACTURER,
    ORG,
    CURRENCY,
    DOCUMENT,
    LOCAL,
];

/// One month of purchases from one vendor, as the purchase cube reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseRow {
    /// The sheet row, as Excel counts.
    pub row: usize,
    /// The posting month.
    pub month: Month,
    /// The buying company code.
    pub company_code: CompanyCode,
    /// The vendor invoiced.
    pub vendor: VendorNo,
    /// The vendor's name, when exported.
    pub vendor_name: Option<String>,
    /// The supplier's BI name.
    pub supplier: SupplierName,
    /// The manufacturer's BI name, when exported.
    pub manufacturer: Option<String>,
    /// The purchasing organisation.
    pub purchasing_org: PurchasingOrg,
    /// The invoice currency.
    pub document_currency: Currency,
    /// The amount in the invoice currency; negative for credit notes.
    pub document_amount: Decimal,
    /// The amount in local currency (EUR).
    pub local_amount: Decimal,
}

/// Reads a purchase export, flat (one row per month) or crosstab (one column
/// per month). When neither layout fits, the flat layout's columns are named.
pub fn purchases(sheet: &Sheet) -> Result<Vec<PurchaseRow>, ImportError> {
    match flat::read(sheet) {
        Err(flat_error @ ImportError::NoHeaderRow { .. }) => {
            crosstab::read(sheet)?.ok_or(flat_error)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};

    use super::*;
    use crate::{Sheet, test_support::t};

    fn sheet(rows: Vec<Vec<crate::Cell>>) -> Sheet {
        Sheet::from_rows("EKV", rows)
    }

    #[test]
    fn test_purchases_fail_without_a_header_row() {
        assert!(matches!(
            purchases(&sheet(vec![vec![t("Vendor")]])),
            Err(ImportError::NoHeaderRow { .. })
        ));
    }

    #[test]
    fn test_purchases_report_the_flat_columns_when_no_layout_fits() -> Result<()> {
        match purchases(&sheet(vec![vec![t("Something")]])) {
            Err(ImportError::NoHeaderRow { expected, .. }) => {
                assert!(expected.contains(&"Posting period"));
            }
            other => bail!("expected NoHeaderRow, got {other:?}"),
        }
        Ok(())
    }
}
