//! The figures from supplier reports: which cell gets which purchases.

mod assign;
mod period;
mod plan;
mod rows;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

pub use self::{
    assign::{RowSuggestion, suggest_rates_count, suggest_rows, suggest_supplier},
    plan::{CellState, Open, PlannedCell, SupplierPlan, Workbook, plan},
    rows::{SupplierRow, read_supplier_rows},
};
use crate::{
    country::Country,
    report::{ReportKey, ReportedVat},
    vat::Vat,
};

/// A product group of a report.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct GroupKey {
    /// The report.
    pub report: ReportKey,
    /// The group as the report writes it.
    pub group: String,
}

/// Purchases that share a VAT column.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct VatKey {
    /// The supplier's number in the workbook.
    pub supplier_id: String,
    /// The rows' common name, see [`SupplierRow::name`].
    pub name: String,
    /// The country.
    pub country: Country,
    /// What the report says, if that counts.
    pub reported: ReportedVat,
}

/// What the user decided about reports. It is kept from quarter to quarter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SupplierChoices {
    /// The supplier's number in the workbook, by report.
    pub suppliers: BTreeMap<ReportKey, String>,
    /// The name of the rows that a product group belongs to.
    pub rows: BTreeMap<GroupKey, String>,
    /// Whether the VAT rates in a report count.
    pub rates_count: BTreeMap<ReportKey, bool>,
    /// The VAT columns chosen by hand.
    pub vats: BTreeMap<VatKey, Vat>,
}
