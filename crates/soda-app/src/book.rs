//! The workbook copy: finds its autoshipment rows and writes a filled copy.

use anyhow::{Context, Result, bail, ensure};
use soda_core::{
    AutoshipRow, AutoshipRows, Content, DetailColumns, Formula, Grid, NewFigure, Quarter, Rates,
    Report, Split, SupplierRow, Value, read_rows, read_supplier_rows,
};
use soda_excel::{CellRef, CellValue, Cells, Change, StoredFormula, StoredValue, Workbook};

/// The sheet with the figures entered by hand.
const FIGURES: &str = "Manual Entries";
/// The sheet with the monthly exchange rates.
const RATES: &str = "Info";
/// The sheet that says which VAT accounts have bookings.
const SPLIT: &str = "FC Split quarterly";

/// What the workbook has for supplier reports.
#[derive(Debug, Clone)]
pub(crate) struct SupplierSheets {
    /// The rows for reports.
    pub(crate) rows: Vec<SupplierRow>,
    /// The columns per country and VAT.
    pub(crate) columns: DetailColumns,
    /// The quarterly split.
    pub(crate) split: Split,
}

impl SupplierSheets {
    /// All three, as the rules take them.
    pub(crate) fn workbook(&self) -> soda_core::Workbook<'_> {
        soda_core::Workbook {
            rows: &self.rows,
            columns: &self.columns,
            split: &self.split,
        }
    }
}

/// Reads a supplier's report from a workbook's bytes.
pub(crate) fn read_report(bytes: Vec<u8>) -> Result<Report> {
    let workbook = Workbook::open(bytes)?;
    for name in workbook.sheet_names() {
        let sheet = Sheet::new(workbook.cells(name)?);
        let report =
            Report::read(&sheet).with_context(|| format!("cannot use the sheet \"{name}\""))?;
        if let Some(report) = report {
            return Ok(report);
        }
    }
    bail!("the app doesn't know this kind of report yet")
}

/// An opened workbook copy.
#[derive(Debug, Clone)]
pub(crate) struct Book {
    workbook: Workbook,
    rows: AutoshipRows,
    rates: Rates,
}

/// A sheet's cells, as the rules see them.
struct Sheet {
    cells: Cells,
    size: (u32, u32),
}

impl Sheet {
    fn new(cells: Cells) -> Self {
        let size = cells.iter().fold((0, 0), |(row, column), (at, _)| {
            (row.max(at.row()), column.max(at.column()))
        });
        Self { cells, size }
    }
}

impl Grid for Sheet {
    fn content(&self, row: u32, column: u32) -> Content {
        let cell = CellRef::new(row, column)
            .ok()
            .and_then(|at| self.cells.get(at));
        let Some(cell) = cell else {
            return Content::default();
        };
        Content {
            value: match &cell.value {
                None => Value::Empty,
                Some(StoredValue::Number(number)) => Value::Number(*number),
                Some(StoredValue::Text(text)) => Value::Text(text.clone()),
                Some(StoredValue::Bool(_) | StoredValue::Error(_)) => Value::Other,
            },
            formula: cell.formula.as_ref().map(|formula| match formula {
                StoredFormula::Own(text) => Formula::Own(text.clone()),
                StoredFormula::Shared => Formula::Shared,
            }),
        }
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }
}

/// A sheet by its name.
fn sheet(workbook: &Workbook, name: &str) -> Result<Sheet> {
    workbook
        .cells(name)
        .map(Sheet::new)
        .with_context(|| format!("cannot use the sheet \"{name}\""))
}

impl Book {
    /// Reads a workbook's bytes.
    pub(crate) fn open(bytes: Vec<u8>) -> Result<Self> {
        let workbook = Workbook::open(bytes)?;
        let rows = read_rows(&sheet(&workbook, FIGURES)?)
            .with_context(|| format!("cannot use the sheet \"{FIGURES}\""))?;
        let rates = Rates::read(&sheet(&workbook, RATES)?, RATES)
            .with_context(|| format!("cannot use the sheet \"{RATES}\""))?;
        Ok(Self {
            workbook,
            rows,
            rates,
        })
    }

    /// The autoshipment rows.
    pub(crate) fn rows(&self) -> &[AutoshipRow] {
        &self.rows.rows
    }

    /// The exchange rates.
    pub(crate) fn rates(&self) -> &Rates {
        &self.rates
    }

    /// What the workbook has for supplier reports.
    pub(crate) fn supplier_sheets(&self) -> Result<SupplierSheets> {
        let figures = sheet(&self.workbook, FIGURES)?;
        let context = || format!("cannot use the sheet \"{FIGURES}\" for reports");
        let columns = DetailColumns::read(&figures).with_context(context)?;
        Ok(SupplierSheets {
            rows: read_supplier_rows(&figures, &columns).with_context(context)?,
            columns,
            split: Split::read(&sheet(&self.workbook, SPLIT)?)
                .with_context(|| format!("cannot use the sheet \"{SPLIT}\""))?,
        })
    }

    /// The column with the autoshipment rows' figures of a quarter.
    pub(crate) fn quarter_column(&self, quarter: Quarter) -> u32 {
        self.rows.first_quarter_column + u32::from(quarter.number()) - 1
    }

    /// The file with `figures` written into their cells, each by its row and
    /// column. The result is read again to make sure it holds them.
    pub(crate) fn filled(&self, figures: &[(u32, u32, NewFigure)]) -> Result<Vec<u8>> {
        let changes = figures
            .iter()
            .map(|(row, column, figure)| {
                Ok(Change {
                    sheet: FIGURES.to_owned(),
                    cell: CellRef::new(*row, *column)?,
                    value: match figure {
                        NewFigure::Number(number) => CellValue::Number(*number),
                        NewFigure::Formula { text, replaces } => CellValue::Formula {
                            text: text.clone(),
                            replaces: replaces.clone(),
                        },
                    },
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let bytes = self.workbook.with_changes(&changes)?;
        let written = Workbook::open(bytes.clone())
            .and_then(|workbook| workbook.cells(FIGURES))
            .context("the filled copy cannot be read again")?;
        for change in &changes {
            let cell = written.get(change.cell);
            let holds = match &change.value {
                CellValue::Number(number) => {
                    cell.and_then(|cell| cell.value.as_ref()) == Some(&StoredValue::Number(*number))
                }
                CellValue::Formula { text, .. } => {
                    cell.and_then(|cell| cell.formula.as_ref())
                        == Some(&StoredFormula::Own(text.clone()))
                }
                CellValue::Text(_) | CellValue::Empty => false,
            };
            ensure!(holds, "{} does not hold its new figure", change.cell);
        }
        Ok(bytes)
    }
}

/// Builds workbooks for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use anyhow::Result;
    use rust_xlsxwriter::Workbook as Writer;

    /// A folder that is gone when it is dropped.
    pub(crate) struct TempDir(PathBuf);

    impl TempDir {
        /// An empty folder; `name` keeps tests apart.
        pub(crate) fn new(name: &str) -> Result<Self> {
            let path = std::env::temp_dir().join(format!("soda-{name}-{}", std::process::id()));
            fs::create_dir_all(&path)?;
            Ok(Self(path))
        }

        /// The folder.
        pub(crate) fn path(&self) -> &Path {
            &self.0
        }

        /// Writes a file into it.
        pub(crate) fn file(&self, name: &str, bytes: &[u8]) -> Result<PathBuf> {
            let path = self.0.join(name);
            fs::write(&path, bytes)?;
            Ok(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            // A folder left behind in the temporary files does no harm.
            fs::remove_dir_all(&self.0).ok();
        }
    }

    /// A workbook with an autoshipment row in row 7 and two report rows of
    /// the supplier Bolt, "Dry" and "Wet". The detail columns K to N are
    /// Poland, Q2 and Q3, uncharged and charged. Both rows have figures for
    /// Q2; Wet has 9 in Q3. The split has charged VAT only.
    pub(crate) fn report_book() -> Result<Vec<u8>> {
        let mut writer = Writer::new();
        let sheet = writer.add_worksheet().set_name("Manual Entries")?;
        let rows: [&[&str]; 6] = [
            &[
                "", "", "", "", "", "", "", "", "", "", "PL", "PL", "PL", "PL",
            ],
            &[
                "", "", "", "", "", "", "", "", "", "", "Q2", "Q2", "Q3", "Q3",
            ],
            &[
                "S_ID",
                "Supplier",
                "Description",
                "Q1",
                "Q2",
                "Q3",
                "Q4",
                "currency",
                "SAP Number",
                "SAP or Supplier",
                "0%/8%",
                "0.08",
                "0%/8%",
                "0.08",
            ],
            &[
                "1",
                "Acme",
                "Autoship - Sales Price",
                "",
                "100",
                "",
                "",
                "EUR",
                "76",
                "SAP",
            ],
            &[
                "4", "Bolt", "Dry", "", "", "", "", "EUR", "77", "Supplier", "", "60",
            ],
            &[
                "4", "Bolt", "Wet", "", "", "", "", "EUR", "77", "Supplier", "", "6", "", "9",
            ],
        ];
        fill(sheet, 3, &rows)?;
        rates(&mut writer)?;
        let split = writer.add_worksheet().set_name("FC Split quarterly")?;
        fill(
            split,
            0,
            &[
                &["1", "PL - deductable 8%", "Tax %", "", "1"],
                &["1", "PL - deductable 8%", "0.08", "Vendor", "3.2026"],
                &["", "", "", "77", "1"],
            ],
        )?;
        Ok(writer.save_to_buffer()?)
    }

    /// Bolt's turnover report from April on: DRY 20 a month, then 10, and
    /// WET 2 a month, then 1; `extra` is one more product group with 5 in
    /// September.
    pub(crate) fn report_file(extra: &str) -> Result<Vec<u8>> {
        let months = ["", "April", "May", "June", "July", "August", "September"];
        let mut writer = Writer::new();
        fill(
            writer.add_worksheet(),
            0,
            &[
                &[
                    "Turnover Report 2026 for Supplier:",
                    "",
                    "Bolt Foods",
                    "Currency:",
                    "EUR",
                ],
                &["Product Groups*", "Fulfilment centre(s) Poland"],
                &months,
                &["Tax Rate", "0", "0", "0", "0", "0", "0"],
                &["DRY", "20", "20", "20", "10", "10", "10"],
                &["WET", "2", "2", "2", "1", "1", "1"],
                &[
                    extra,
                    "",
                    "",
                    "",
                    "",
                    "",
                    if extra.is_empty() { "" } else { "5" },
                ],
                &["Total"],
            ],
        )?;
        Ok(writer.save_to_buffer()?)
    }

    /// Adds the sheet with USD rates for July and August 2026.
    fn rates(writer: &mut Writer) -> Result<()> {
        let info = writer.add_worksheet().set_name("Info")?;
        info.write_string(2, 0, "Average of USD")?;
        for (column, (day, rate)) in (1..).zip([(46_204, 1.1), (46_235, 1.2), (46_266, 0.0)]) {
            info.write_number(1, column, day)?;
            if rate > 0.0 {
                info.write_number(2, column, rate)?;
            }
        }
        Ok(())
    }

    /// Writes texts and numbers from a row on, counted from 0.
    fn fill(sheet: &mut rust_xlsxwriter::Worksheet, first: u32, rows: &[&[&str]]) -> Result<()> {
        for (row, cells) in (first..).zip(rows) {
            for (column, text) in (0..).zip(*cells) {
                if let Ok(number) = text.parse::<f64>() {
                    sheet.write_number(row, column, number)?;
                } else if !text.is_empty() {
                    sheet.write_string(row, column, *text)?;
                }
            }
        }
        Ok(())
    }

    /// The columns of the sheet with the figures.
    const HEAD: [&str; 9] = [
        "S_ID",
        "Supplier",
        "Description",
        "Q1",
        "Q2",
        "Q3",
        "Q4",
        "currency",
        "Comments",
    ];

    /// A workbook with these rows from row 7 on, in the order of [`HEAD`],
    /// and USD rates for July and August 2026. "" is empty, "=" starts a
    /// formula, and what looks like a number is one.
    pub(crate) fn workbook(rows: &[[&str; 8]]) -> Result<Vec<u8>> {
        let mut writer = Writer::new();
        let sheet = writer.add_worksheet().set_name("Manual Entries")?;
        for (column, name) in (0..).zip(HEAD) {
            sheet.write_string(5, column, name)?;
        }
        for (row, cells) in (6..).zip(rows) {
            for (column, text) in (0..).zip(cells) {
                if text.starts_with('=') {
                    sheet.write_formula(row, column, *text)?;
                } else if let Ok(number) = text.parse::<f64>() {
                    sheet.write_number(row, column, number)?;
                } else if !text.is_empty() {
                    sheet.write_string(row, column, *text)?;
                }
            }
        }
        rates(&mut writer)?;
        Ok(writer.save_to_buffer()?)
    }
}

#[cfg(test)]
mod tests {
    use super::{test_support::workbook, *};

    fn q3() -> Result<Quarter> {
        Quarter::new(2026, 3).context("a valid quarter")
    }

    #[test]
    fn test_book_finds_rows_and_rates() -> Result<()> {
        let book = Book::open(workbook(&[
            [
                "1",
                "Acme",
                "Autoship - Sales Price",
                "5",
                "",
                "",
                "",
                "USD",
            ],
            ["1", "Acme", "Total", "5", "", "", "", "USD"],
        ])?)?;
        assert_eq!(book.rows().len(), 1);
        let rates = book.rates().get("USD", q3()?).context("no rates")?;
        assert_eq!(rates.cells, "Info!$B$3:$D$3");
        assert_eq!(rates.missing, [9]);
        Ok(())
    }

    #[test]
    fn test_book_writes_figures_into_the_quarters_column() -> Result<()> {
        let old = "5*AVERAGE(Info!$B$3:$D$3)";
        let book = Book::open(workbook(&[
            [
                "1",
                "Acme",
                "Autoship - Sales Price",
                "5",
                "",
                "",
                "",
                "EUR",
            ],
            [
                "2",
                "Bolt",
                "Autoship - Sales Price",
                "5",
                "",
                &format!("={old}"),
                "",
                "USD",
            ],
        ])?)?;
        let new = "7*AVERAGE(Info!$B$3:$D$3)";
        let column = book.quarter_column(q3()?);
        let filled = book.filled(&[
            (7, column, NewFigure::Number("12.5".parse()?)),
            (
                8,
                column,
                NewFigure::Formula {
                    text: new.to_owned(),
                    replaces: Some(old.to_owned()),
                },
            ),
        ])?;
        let amounts: Vec<_> = Book::open(filled)?
            .rows()
            .iter()
            .map(|row| q3().map(|quarter| row.figure(quarter).amount()))
            .collect::<Result<_>>()?;
        assert_eq!(amounts, [Some("12.5".parse()?), Some(7.into())]);
        Ok(())
    }

    #[test]
    fn test_book_names_the_sheet_it_cannot_use() {
        let bytes = rust_xlsxwriter::Workbook::new().save_to_buffer();
        let error = bytes.map(|bytes| Book::open(bytes).err());
        assert!(
            matches!(&error, Ok(Some(error)) if format!("{error:#}").contains("Manual Entries")),
            "{error:?}"
        );
    }
}
