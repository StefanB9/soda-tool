//! Sales from the BI sales cube: net sales per main supplier, country and
//! month. Autoship sales use the same layout.

mod crosstab;
mod flat;

use rust_decimal::Decimal;
use soda_core::{Country, MainSupplierId, Month};

use crate::{ImportError, Sheet, header::Column};

const MONTH: Column = Column::required("SO Date - Year Month", &["Year Month"]);
const YEAR: Column = Column::required("order_yr", &["Calendar year", "Year"]);
const MONTH_NUMBER: Column = Column::required("order_mth", &["Calendar month", "Month number"]);
const MAIN_SUPPLIER: Column =
    Column::required("PhyA Main Supplier", &["main_supplier_id", "Main supplier"]);
const MAIN_SUPPLIER_NAME: Column = Column::optional("Main supplier name", &["main_supplier_name"]);
const COUNTRY: Column =
    Column::required("SO Target Country ISO Code", &["Target country", "Country"]);
const NET_SALES: Column = Column::required("Net Sales", &["net_sales"]);
const WEIGHT: Column = Column::optional("Weight (kg)", &["weight_kg"]);

/// One month of net sales of a main supplier's goods into one country.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SalesRow {
    /// The sheet row, as Excel counts.
    pub row: usize,
    /// The order month.
    pub month: Month,
    /// The main supplier, as the sales data names it.
    pub main_supplier: MainSupplierId,
    /// The main supplier's name, when exported.
    pub main_supplier_name: Option<String>,
    /// The customer's country.
    pub country: Country,
    /// Net sales in EUR; negative for returns.
    pub net_sales: Decimal,
    /// The weight sold in kilograms, when exported.
    pub weight_kg: Option<Decimal>,
}

/// Reads a sales or autoship sales export, flat or crosstab. When neither
/// layout fits, the flat layout's columns are named.
pub fn sales(sheet: &Sheet) -> Result<Vec<SalesRow>, ImportError> {
    match flat::read(sheet) {
        Err(flat_error @ ImportError::NoHeaderRow { .. }) => {
            crosstab::read(sheet)?.ok_or(flat_error)
        }
        other => other,
    }
}
