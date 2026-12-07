//! Command-line interface.

mod args;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

pub(crate) use args::{
    AdjustArgs, BaseArg, BaseArgs, FigureArgs, ImportArgs, MeasureArg, SourceArg, SupplierArgs,
};
use clap::{Parser, Subcommand};
use soda_core::Month;

/// soda-tool command-line runner.
#[derive(Debug, Parser)]
#[command(name = "soda", version, about)]
pub(crate) struct Cli {
    /// The database file. Default: the `SODA_DB` variable, else
    /// `%APPDATA%\soda\soda.db`.
    #[arg(long, global = true)]
    pub(crate) db: Option<PathBuf>,
    /// What to do.
    #[command(subcommand)]
    pub(crate) command: Command,
}

/// Top-level subcommands.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub(crate) enum Command {
    /// Log the version and exit.
    Info,
    /// Import a sheet as a batch; it replaces the months it covers.
    Import(ImportArgs),
    /// List the import batches and which months later batches replaced.
    Batches,
    /// Show a base's monthly figures and the rows it could not count.
    Base(BaseArgs),
    /// Record the contractor a company code books for.
    Contractor {
        /// The company code.
        company_code: String,
        /// The contractor's name.
        name: String,
        /// Its purchasing organisation.
        purchasing_org: String,
    },
    /// List the contractors.
    Contractors,
    /// Import the main-supplier mapping from a sheet.
    Map {
        /// The workbook.
        file: PathBuf,
        /// The sheet; may be left out if the workbook has only one.
        #[arg(long)]
        sheet: Option<String>,
    },
    /// List the main-supplier mapping.
    Mapping,
    /// Enter a figure from a supplier report.
    Figure(FigureArgs),
    /// List a supplier's current figures.
    Figures(SupplierArgs),
    /// Adjust an imported base in one month.
    Adjust(AdjustArgs),
    /// List a supplier's current adjustments.
    Adjustments(SupplierArgs),
    /// List the current exchange rates of some months.
    Rates {
        /// The first month, YYYY-MM.
        from: Month,
        /// The last month, YYYY-MM.
        to: Month,
    },
}
