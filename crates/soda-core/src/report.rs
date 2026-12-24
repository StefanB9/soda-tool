//! What suppliers report: purchases by product group, country and month.

mod invoices;
#[cfg(test)]
mod tests;
mod turnover;

use rust_decimal::Decimal;

use crate::{
    country::Country,
    error::CoreError,
    layout::{Grid, Value},
    same_amount,
};

/// What a report says about the VAT of a purchase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ReportedVat {
    /// Nothing.
    Unknown,
    /// A rate in percent.
    Rate(Decimal),
    /// Shipped within the country.
    Domestic,
    /// Shipped across a border.
    CrossBorder,
}

/// How a report is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ReportFormat {
    /// Product groups by country, month and rate.
    Turnover,
    /// A list of invoices with their brands.
    InvoicesByBrand,
    /// A list of invoices with their countries.
    InvoicesByCountry,
}

/// Recognises a supplier's report in the next quarter.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReportKey {
    /// The layout.
    pub format: ReportFormat,
    /// The supplier's name in the report; "" if it has none.
    pub supplier: String,
}

/// One purchase, or the sum of several.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportLine {
    /// The product group; "" if the report has none.
    pub group: String,
    /// The country as the report writes it.
    pub place: String,
    /// The country, if it has a fulfilment centre.
    pub country: Option<Country>,
    /// The month, 1 to 12.
    pub month: u8,
    /// What the report says about VAT.
    pub vat: ReportedVat,
    /// The amount.
    pub amount: Decimal,
}

/// A supplier's report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// How it is laid out.
    pub format: ReportFormat,
    /// The supplier's name, if the report has one.
    pub supplier: Option<String>,
    /// The year of the purchases.
    pub year: u16,
    /// The currency of the amounts.
    pub currency: String,
    /// Every purchase that is not 0.
    pub lines: Vec<ReportLine>,
    /// The total the report states itself.
    pub stated_total: Option<Decimal>,
}

impl Report {
    /// Reads a sheet; `None` if it has no known format.
    pub fn read(grid: &impl Grid) -> Result<Option<Self>, CoreError> {
        match turnover::read(grid)? {
            Some(report) => Ok(Some(report)),
            None => invoices::read(grid),
        }
    }

    /// What the report is recognised by in the next quarter.
    pub fn key(&self) -> ReportKey {
        ReportKey {
            format: self.format,
            supplier: self.supplier.clone().unwrap_or_default(),
        }
    }

    /// The sum of all lines.
    pub fn total(&self) -> Decimal {
        self.lines.iter().map(|line| line.amount).sum()
    }

    /// True if the lines add up to the report's own total.
    pub fn adds_up(&self) -> bool {
        self.stated_total
            .is_none_or(|stated| same_amount(stated, self.total()))
    }
}

/// A cell's amount, if it is a number.
fn amount(grid: &impl Grid, row: u32, column: u32) -> Option<Decimal> {
    match grid.content(row, column).value {
        Value::Number(amount) => Some(amount),
        Value::Empty | Value::Text(_) | Value::Error(_) | Value::Other => None,
    }
}
