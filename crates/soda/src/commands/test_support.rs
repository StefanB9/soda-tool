//! Helpers for command tests: synthetic workbooks, files in memory, a fixed
//! clock and an in-memory store.

use std::{
    collections::BTreeMap,
    future::Future,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result};
use jiff::Timestamp;
use rust_xlsxwriter::Workbook;
use soda_store::{Actor, Clock, SqliteStore};

use super::{Files, run};
use crate::cli::Cli;

/// A cell to write.
pub(crate) enum Cell {
    T(&'static str),
    N(f64),
}

/// An `.xlsx` with the given sheets, each from A1.
pub(crate) fn xlsx(sheets: &[(&str, &[&[Cell]])]) -> Result<Vec<u8>> {
    let mut workbook = Workbook::new();
    for &(name, rows) in sheets {
        let sheet = workbook.add_worksheet();
        sheet.set_name(name)?;
        for (row, cells) in rows.iter().enumerate() {
            let row = u32::try_from(row)?;
            for (column, cell) in cells.iter().enumerate() {
                let column = u16::try_from(column)?;
                match cell {
                    Cell::T(text) => sheet.write_string(row, column, *text)?,
                    Cell::N(number) => sheet.write_number(row, column, *number)?,
                };
            }
        }
    }
    Ok(workbook.save_to_buffer()?)
}

/// Files held in memory.
#[derive(Debug, Default)]
pub(crate) struct MemoryFiles(pub(crate) BTreeMap<PathBuf, Vec<u8>>);

impl Files for MemoryFiles {
    fn read(&self, path: &Path) -> Result<Vec<u8>> {
        self.0
            .get(path)
            .cloned()
            .with_context(|| format!("no file {}", path.display()))
    }
}

/// Always the same moment.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        Timestamp::UNIX_EPOCH
    }
}

pub(crate) async fn store() -> Result<SqliteStore<FixedClock>> {
    SqliteStore::in_memory(FixedClock, Actor::new("tester")?).await
}

/// Runs a command line against `store` and `files`; returns what it printed.
pub(crate) async fn soda(
    store: &SqliteStore<FixedClock>,
    files: &MemoryFiles,
    args: &[&str],
) -> Result<String> {
    use clap::Parser;
    let cli = Cli::try_parse_from(std::iter::once("soda").chain(args.iter().copied()))?;
    let mut out = Vec::new();
    run(cli.command, store, files, &mut out).await?;
    Ok(String::from_utf8(out)?)
}

/// Fails a test that takes longer than ten seconds.
pub(crate) async fn within<T>(test: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::time::timeout(Duration::from_secs(10), test)
        .await
        .context("the test timed out")?
}

/// The header of a flat purchase export.
const PURCHASE_HEADER: &[Cell] = &[
    Cell::T("Calendar year"),
    Cell::T("Posting period"),
    Cell::T("Company code"),
    Cell::T("Vendor"),
    Cell::T("Supplier (manual)"),
    Cell::T("Purch. Org."),
    Cell::T("Document foreign currency"),
    Cell::T("Amount in document currency"),
    Cell::T("Amount in local currency EUR"),
];

/// A flat purchase export in EUR, sheet "EKV": per row the 2026 posting
/// period, company code, vendor, supplier and amount.
pub(crate) fn purchase_workbook(
    rows: &[(f64, &'static str, &'static str, &'static str, f64)],
) -> Result<Vec<u8>> {
    let lines: Vec<Vec<Cell>> = rows
        .iter()
        .map(|&(period, company, vendor, supplier, amount)| {
            vec![
                Cell::N(2026.0),
                Cell::N(period),
                Cell::T(company),
                Cell::T(vendor),
                Cell::T(supplier),
                Cell::T("ORG1"),
                Cell::T("EUR"),
                Cell::N(amount),
                Cell::N(amount),
            ]
        })
        .collect();
    let mut sheet: Vec<&[Cell]> = Vec::with_capacity(lines.len() + 1);
    sheet.push(PURCHASE_HEADER);
    sheet.extend(lines.iter().map(Vec::as_slice));
    xlsx(&[("EKV", &sheet)])
}

/// Files by name.
pub(crate) fn files(named: Vec<(&str, Vec<u8>)>) -> MemoryFiles {
    MemoryFiles(
        named
            .into_iter()
            .map(|(name, bytes)| (PathBuf::from(name), bytes))
            .collect(),
    )
}
