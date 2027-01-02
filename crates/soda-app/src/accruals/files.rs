//! Reads what a closing needs and writes its file.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use rust_decimal::Decimal;
use soda_core::{
    Accounts, CONDITIONS, Calculation, Closing, CutOff, Grid, KeptLine, OutputBook, ProposalSheets,
    Proposals, Quarter, Value,
};
use soda_excel::{Workbook, save_new};
use soda_store::AccrualFile;

use crate::{
    files::file_name,
    outputs::files::{amounts_workbook, free_name, open_book},
    sheet::sheet,
};

/// The sheet with the suppliers' estimates.
const ESTIMATES: &str = "SAT_EST_CALC";

/// What a closing needs from a workbook.
#[derive(Debug, Clone)]
pub(crate) struct OpenedAccruals {
    pub(crate) book: OutputBook,
    pub(crate) calculation: Calculation,
    pub(crate) proposals: Proposals,
}

/// Reads and calculates a workbook; `today` counts if it does not say which
/// quarter it is set to.
pub(crate) fn open_accruals(bytes: Vec<u8>, today: Quarter) -> Result<OpenedAccruals> {
    let opened = open_book(bytes, today)?;
    let proposals = Proposals::read(&ProposalSheets {
        conditions: &sheet(&opened.workbook, CONDITIONS)?,
        estimates: &sheet(&opened.workbook, ESTIMATES)?,
    })
    .context("cannot read the drafts and estimates")?;
    Ok(OpenedAccruals {
        book: opened.book,
        calculation: opened.calculation,
        proposals,
    })
}

/// A closing to be written.
#[derive(Debug, Clone)]
pub(crate) struct AccrualOrder {
    pub(crate) closing: Closing,
    pub(crate) accounts: Accounts,
    pub(crate) day: u32,
    pub(crate) cut_off: Option<CutOff>,
}

/// The file's content, checked.
pub(crate) fn accrual_bytes(order: &AccrualOrder) -> Result<Vec<u8>> {
    let accounts = &order.accounts;
    ensure!(
        ![&accounts.price_reduction, &accounts.service]
            .iter()
            .any(|account| account.trim().is_empty()),
        "Fill in both accounts under Adjustments first."
    );
    let sheets = order.closing.sheets(accounts, order.cut_off);
    let bytes = amounts_workbook(&sheets, |name| if name == "Summary" { 2 } else { 1 })?;
    // The details have to add up to what is accrued.
    let written = Workbook::open(bytes.clone())
        .and_then(|workbook| sheet(&workbook, "Details"))
        .context("the new file cannot be read again")?;
    let width = sheets
        .iter()
        .find(|sheet| sheet.name == "Details")
        .and_then(|sheet| sheet.rows.first())
        .map_or(0, Vec::len);
    let last = u32::try_from(width)?;
    for (column, expected) in [
        (last - 1, |line: &KeptLine| line.totals.ifrs),
        (last, |line: &KeptLine| line.totals.hgb),
    ] as [(u32, fn(&KeptLine) -> Decimal); 2]
    {
        let found: Decimal = (2..=written.size().0)
            .filter_map(|row| match written.content(row, column).value {
                Value::Number(number) => Some(number),
                _ => None,
            })
            .sum();
        let kept: Decimal = order.closing.kept().iter().map(expected).sum();
        ensure!(
            (found - kept).abs() <= Decimal::new(1, 2),
            "the new file does not hold the amounts it should; nothing was written"
        );
    }
    Ok(bytes)
}

/// Writes the file into a folder; a name that is taken gets a number.
pub(crate) fn write_accruals(
    order: &AccrualOrder,
    bytes: &[u8],
    folder: &Path,
) -> Result<(PathBuf, AccrualFile)> {
    let month = order.closing.month;
    let stem = format!("Accruals_{:04}_{:02}", month.year(), month.number());
    let path = free_name(folder, &stem, "xlsx");
    save_new(&path, bytes)?;
    let file = AccrualFile {
        name: file_name(&path),
        month,
        day: order.day,
        lines: order.closing.kept(),
    };
    Ok((path, file))
}
