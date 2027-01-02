//! Checks a workbook copy as a whole.

use std::{
    num::NonZero,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use anyhow::{Context, Result, anyhow};
use soda_core::{
    CONDITIONS, Cause, Check, CheckSheets, Data, ErrorCell, INFO, SPLIT, Split, check, has_weights,
    wrong_years,
};
use soda_excel::{StoredValue, Workbook};
use tracing::warn;

use crate::{
    book::FIGURES,
    sheet::Sheet,
    sources::{SourceLine, SourcePaths, SourceSheets},
};

/// The sheet with the purchase volumes.
pub(crate) const BASE: &str = "Base Data";
/// The sheet with the estimates per quarter.
const ESTIMATES: &str = "Quarter Estimation";
/// The sheets the rules read; of all others only the errors matter.
const NEEDED: [&str; 6] = [CONDITIONS, FIGURES, BASE, ESTIMATES, INFO, SPLIT];
/// Large sheets take much memory while they are read.
const MOST_THREADS: usize = 6;

/// Reads every sheet, applies all rules and compares the workbook with the
/// files it takes its data from.
pub(crate) fn check_workbook(
    bytes: Vec<u8>,
    paths: &SourcePaths,
) -> Result<(Check, Vec<SourceLine>)> {
    let workbook = Workbook::open(bytes)?;
    let (contents, sources) = thread::scope(|scope| {
        let sources = scope.spawn(|| SourceSheets::read(paths));
        (read_all(&workbook), sources.join())
    });
    let (sheets, errors) = contents?;
    let sources = sources.map_err(|_| anyhow!("reading a source file failed unexpectedly"))?;
    let sheet = |name: &str| {
        sheets
            .iter()
            .find(|(found, _)| *found == name)
            .map(|(_, sheet)| sheet)
            .with_context(|| format!("the workbook has no sheet \"{name}\""))
    };
    // Without a readable split the quarters of the others are compared.
    let split = Split::read(sheet(SPLIT)?)
        .with_context(|| format!("cannot use the sheet \"{SPLIT}\""))?
        .quarter();
    let mut check = check(&CheckSheets {
        conditions: sheet(CONDITIONS)?,
        figures: sheet(FIGURES)?,
        base: sheet(BASE)?,
        estimates: sheet(ESTIMATES)?,
        info: sheet(INFO)?,
        split,
        errors: &errors,
    })
    .context("cannot check the workbook")?;
    let lines = sources.compare(&sheets, check.quarter, &mut check.findings);
    if let Some(quarter) = check.quarter {
        match workbook.queries() {
            Ok(queries) => check
                .findings
                .extend(wrong_years(&queries.unwrap_or_default(), quarter.year())),
            // All other checks still count.
            Err(error) => warn!(error = format!("{error:#}"), "the queries are not checked"),
        }
    }
    // Months that are still running are only a note.
    check
        .findings
        .sort_by_key(|finding| matches!(finding.cause, Cause::Outdated { running: true, .. }));
    Ok((check, lines))
}

/// The needed sheets by name, and every cell with an error.
type Contents<'a> = (Vec<(&'a str, Sheet)>, Vec<ErrorCell>);

/// Reads all sheets, some at the same time.
fn read_all(workbook: &Workbook) -> Result<Contents<'_>> {
    let names: Vec<&str> = workbook.sheet_names().collect();
    let threads = thread::available_parallelism()
        .map_or(1, NonZero::get)
        .min(MOST_THREADS);
    let next = AtomicUsize::new(0);
    let read = || -> Result<Contents<'_>> {
        let (mut sheets, mut errors) = (Vec::new(), Vec::new());
        while let Some(&name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
            let cells = workbook
                .cells(name)
                .with_context(|| format!("cannot use the sheet \"{name}\""))?;
            errors.extend(cells.iter().filter_map(|(at, cell)| match &cell.value {
                Some(StoredValue::Error(code)) => Some(ErrorCell {
                    sheet: name.to_owned(),
                    row: at.row(),
                    column: at.column(),
                    code: code.clone(),
                }),
                _ => None,
            }));
            let sheet = Sheet::new(cells);
            let has_data = Data::ALL.iter().any(|data| data.sheet() == Some(name));
            if NEEDED.contains(&name) || has_data || has_weights(&sheet) {
                sheets.push((name, sheet));
            }
        }
        Ok((sheets, errors))
    };
    thread::scope(|scope| {
        let running: Vec<_> = (0..threads).map(|_| scope.spawn(read)).collect();
        let (mut sheets, mut errors) = (Vec::new(), Vec::new());
        for thread in running {
            let (more_sheets, more_errors) = thread
                .join()
                .map_err(|_| anyhow!("reading a sheet failed unexpectedly"))??;
            sheets.extend(more_sheets);
            errors.extend(more_errors);
        }
        Ok((sheets, errors))
    })
}

/// Builds workbooks for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use anyhow::Result;
    use rust_xlsxwriter::{Formula, Workbook as Writer};

    use crate::book::test_support::{fill, saved_by_excel};

    /// A workbook set to Q3 2026. Acme's conditions from W-2 on look for
    /// "Autoship", which stands in Bolt's row 3: 2% of 100 are at stake in
    /// each. The sheet "Pivot" shows an error in B2.
    pub(crate) fn check_book(lost: &[&str]) -> Result<Vec<u8>> {
        check_book_with(lost, "0.02")
    }

    /// The same with another discount in each condition.
    pub(crate) fn check_book_with(lost: &[&str], discount: &str) -> Result<Vec<u8>> {
        let mut writer = Writer::new();
        let head = [
            "Condition ID",
            "Supplier (manual)",
            "Marker Supplier (manual)",
            "Description (on JV)",
            "Considered as…",
            "status of agreement (categorisation)",
            "Condition to be not considered",
            "Match Manual Entries",
            "Identifier (for match only)",
            "x-rate",
            "Base 2026",
            "reached Level in %",
            "value considered (€)",
            "Status Check",
            "Check Marker PV Share",
            "Supplier Country",
            "Nettowert Q1",
            "Nettowert Q2",
            "Nettowert Q3",
            "Nettowert Q4",
            "Δ Invoiced (curr.) Total ",
            "Check Service",
            "Discount in € / %",
            "Growth level 1",
            "Discount level 1",
        ];
        let line = |id, identifier, base| {
            [
                id, "Acme", "Acme-X", "Discount", "Service", "certain", "", "Manual", identifier,
                "1", base, "0.02", base, "ok", "", "DE", "", "", "", "", "", "-", "in %", "0",
                discount,
            ]
        };
        let lines: Vec<_> = lost.iter().map(|id| line(id, "Autoship", "0")).collect();
        let first = line("W-1", "Total", "50");
        let mut rows: Vec<&[&str]> = vec![&["reporting Quarter", "Q3"], &head, &first];
        rows.extend(lines.iter().map(<[_; 25]>::as_slice));
        let sheets: [(&str, &[&[&str]]); 6] = [
            ("Combined - Details", &rows),
            (
                "Manual Entries",
                &[
                    &["Supplier", "Description", "Q1", "Q2", "Q3", "Q4"],
                    &["Acme", "Total", "10", "20", "20"],
                    &["Bolt", "Autoship", "40", "60"],
                ],
            ),
            (
                "Base Data",
                &[
                    &[
                        "Match Supplier & Contractor",
                        "Supplier (manual)",
                        "Contractor",
                        "Sum of PV Sep 26",
                    ],
                    &["Acme-X", "Acme", "X", "100"],
                ],
            ),
            (
                "Quarter Estimation",
                &[&["Match Supplier & Contractor"], &["Acme-X"]],
            ),
            ("Info", &[&["Reporting Month", "46234"]]),
            (
                "FC Split quarterly",
                &[
                    &["1", "PL - deductable 8%", "Tax %", "", "1"],
                    &["1", "PL - deductable 8%", "0.08", "Vendor", "3.2026"],
                ],
            ),
        ];
        for (name, rows) in sheets {
            fill(writer.add_worksheet().set_name(name)?, 0, rows)?;
        }
        writer.add_worksheet().set_name("Pivot")?.write_formula(
            1,
            1,
            Formula::new("=1/0").set_result("#DIV/0!"),
        )?;
        saved_by_excel(writer.save_to_buffer()?)
    }
}

#[cfg(test)]
mod tests {
    use soda_core::Quarter;

    use super::{test_support::check_book, *};

    #[test]
    fn test_check_workbook_reads_every_sheet() -> Result<()> {
        let (check, _) = check_workbook(check_book(&["W-2"])?, &SourcePaths::new())?;
        assert_eq!(check.quarter, Quarter::new(2026, 3));
        let [lost, pivot] = check.findings.as_slice() else {
            anyhow::bail!("other findings: {:?}", check.findings);
        };
        assert_eq!(lost.effect, Some(2.into()));
        assert_eq!(
            pivot.cause,
            Cause::Errors {
                sheet: "Pivot".to_owned()
            }
        );
        let cell = pivot.places.first().map(|place| place.cell.as_str());
        assert_eq!(cell, Some("B2"));
        Ok(())
    }

    #[test]
    fn test_check_workbook_names_a_missing_sheet() -> Result<()> {
        let mut writer = rust_xlsxwriter::Workbook::new();
        writer.add_worksheet().set_name("Info")?;
        let error = check_workbook(writer.save_to_buffer()?, &SourcePaths::new()).err();
        let error = error.map(|error| format!("{error:#}"));
        assert_eq!(
            error.as_deref(),
            Some("the workbook has no sheet \"FC Split quarterly\"")
        );
        Ok(())
    }
}
