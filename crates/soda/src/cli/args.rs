//! The arguments of the subcommands.

use std::path::PathBuf;

use clap::{Args, ValueEnum};
use jiff::civil::Date;
use rust_decimal::Decimal;
use soda_core::Month;

/// What an import reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum SourceArg {
    /// BI purchase volume.
    Purchases,
    /// SAP corrections to the purchase volume.
    Corrections,
    /// Net sales.
    Sales,
    /// Autoship net sales.
    Autoship,
    /// Article quantities with nominal weights (needs --supplier,
    /// --contractor, --from and --to).
    Articles,
    /// Monthly BMF exchange rates.
    Rates,
}

/// `soda import`.
#[derive(Debug, PartialEq, Eq, Args)]
pub(crate) struct ImportArgs {
    /// What the sheet holds.
    pub(crate) source: SourceArg,
    /// The workbook (.xlsx or .xlsm).
    pub(crate) file: PathBuf,
    /// The sheet; may be left out if the workbook has only one.
    #[arg(long)]
    pub(crate) sheet: Option<String>,
    /// The supplier an article sheet belongs to.
    #[arg(long)]
    pub(crate) supplier: Option<String>,
    /// The supplier's contractor, for an article sheet.
    #[arg(long)]
    pub(crate) contractor: Option<String>,
    /// The first day an article sheet's quantities cover, YYYY-MM-DD.
    #[arg(long)]
    pub(crate) from: Option<Date>,
    /// The last day an article sheet's quantities cover, YYYY-MM-DD.
    #[arg(long)]
    pub(crate) to: Option<Date>,
}

/// The kind of lines a base counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum BaseArg {
    /// Purchases.
    Purchases,
    /// All sales.
    Sales,
    /// Autoship sales.
    Autoship,
}

/// What a base measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub(crate) enum MeasureArg {
    /// Net value.
    #[default]
    Value,
    /// Weight in tonnes.
    Tonnes,
}

/// A supplier: Supplier (manual) and contractor.
#[derive(Debug, PartialEq, Eq, Args)]
pub(crate) struct SupplierArgs {
    /// Supplier (manual).
    pub(crate) supplier: String,
    /// The contractor.
    pub(crate) contractor: String,
}

/// `soda base`.
#[derive(Debug, PartialEq, Eq, Args)]
pub(crate) struct BaseArgs {
    /// The supplier.
    #[command(flatten)]
    pub(crate) supplier: SupplierArgs,
    /// The kind of lines counted.
    pub(crate) base: BaseArg,
    /// The first day, YYYY-MM-DD.
    pub(crate) from: Date,
    /// The last day, YYYY-MM-DD.
    pub(crate) to: Date,
    /// What is measured.
    #[arg(long, value_enum, default_value_t)]
    pub(crate) measure: MeasureArg,
    /// The currency of the figures.
    #[arg(long, default_value = "EUR")]
    pub(crate) currency: String,
    /// Use supplier-report figures instead of imported rows.
    #[arg(long)]
    pub(crate) figures: bool,
    /// Count only these SAP vendors (purchases).
    #[arg(long = "vendor")]
    pub(crate) vendors: Vec<String>,
    /// Count only these customer countries (sales).
    #[arg(long = "country")]
    pub(crate) countries: Vec<String>,
    /// Count only these product groups (figures).
    #[arg(long = "group")]
    pub(crate) groups: Vec<String>,
}

/// `soda figure`.
#[derive(Debug, PartialEq, Eq, Args)]
pub(crate) struct FigureArgs {
    /// The supplier reporting it.
    #[command(flatten)]
    pub(crate) supplier: SupplierArgs,
    /// What the figure measures.
    pub(crate) base: BaseArg,
    /// The first day it covers, YYYY-MM-DD.
    pub(crate) from: Date,
    /// The last day it covers, YYYY-MM-DD.
    pub(crate) to: Date,
    /// The product group, if the figure is for one.
    #[arg(long)]
    pub(crate) group: Option<String>,
    /// The value reported.
    #[arg(long, allow_hyphen_values = true)]
    pub(crate) amount: Option<Decimal>,
    /// The value's currency.
    #[arg(long, default_value = "EUR")]
    pub(crate) currency: String,
    /// The weight reported, in tonnes.
    #[arg(long)]
    pub(crate) tonnes: Option<Decimal>,
    /// Where it comes from, such as the report's name.
    #[arg(long)]
    pub(crate) note: String,
}

/// `soda adjust`.
#[derive(Debug, PartialEq, Eq, Args)]
pub(crate) struct AdjustArgs {
    /// The supplier.
    #[command(flatten)]
    pub(crate) supplier: SupplierArgs,
    /// The base adjusted.
    pub(crate) base: BaseArg,
    /// The month, YYYY-MM.
    pub(crate) month: Month,
    /// The amount added; negative to reduce.
    #[arg(allow_hyphen_values = true)]
    pub(crate) amount: Decimal,
    /// The amount's currency.
    #[arg(long, default_value = "EUR")]
    pub(crate) currency: String,
    /// The SAP vendor, for a purchase adjustment that belongs to one.
    #[arg(long)]
    pub(crate) vendor: Option<String>,
    /// The number of the adjustment this one replaces.
    #[arg(long)]
    pub(crate) replaces: Option<i64>,
    /// Why.
    #[arg(long)]
    pub(crate) note: String,
}
