//! The commands that read and write the store.

mod import;
mod manual;
mod report;
#[cfg(test)]
pub(crate) mod test_support;

use std::{io::Write, path::Path};

use anyhow::{Context, Result};
use soda_core::{BaseKind, Contractor, SupplierId, SupplierName};
use soda_store::Repository;

use crate::cli::{BaseArg, Command, SupplierArgs};

/// Reads input files, as a trait so tests keep them in memory.
pub(crate) trait Files {
    /// The bytes of the file at `path`.
    fn read(&self, path: &Path) -> Result<Vec<u8>>;
}

/// The real file system.
pub(crate) struct SystemFiles;

impl Files for SystemFiles {
    fn read(&self, path: &Path) -> Result<Vec<u8>> {
        std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))
    }
}

/// Runs a store command, writing its report to `out`.
pub(crate) async fn run(
    command: Command,
    store: &impl Repository,
    files: &impl Files,
    out: &mut impl Write,
) -> Result<()> {
    match command {
        Command::Info => Ok(()),
        Command::Import(args) => import::import(&args, store, files, out).await,
        Command::Map { file, sheet } => {
            import::map(&file, sheet.as_deref(), store, files, out).await
        }
        Command::Batches => report::batches(store, out).await,
        Command::Base(args) => report::base(&args, store, out).await,
        Command::Rates { from, to } => report::rates(from, to, store, out).await,
        Command::Mapping => report::mapping(store, out).await,
        Command::Contractor {
            company_code,
            name,
            purchasing_org,
        } => manual::contractor(&company_code, &name, &purchasing_org, store).await,
        Command::Contractors => manual::contractors(store, out).await,
        Command::Figure(args) => manual::figure(&args, store, out).await,
        Command::Figures(args) => manual::figures(&args, store, out).await,
        Command::Adjust(args) => manual::adjust(&args, store, out).await,
        Command::Adjustments(args) => manual::adjustments(&args, store, out).await,
    }
}

/// The supplier the arguments name.
fn supplier(args: &SupplierArgs) -> Result<SupplierId> {
    Ok(SupplierId::new(
        SupplierName::new(&args.supplier).context("invalid supplier")?,
        Contractor::new(&args.contractor).context("invalid contractor")?,
    ))
}

/// The base kind an argument names.
fn base_kind(base: BaseArg) -> BaseKind {
    match base {
        BaseArg::Purchases => BaseKind::Purchases,
        BaseArg::Sales => BaseKind::Sales,
        BaseArg::Autoship => BaseKind::AutoshipSales,
    }
}

/// The stored name of a base kind, for reports.
fn base_name(base: BaseKind) -> &'static str {
    match base {
        BaseKind::Purchases => "purchases",
        BaseKind::Sales => "sales",
        BaseKind::AutoshipSales => "autoship",
    }
}
