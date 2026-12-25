//! Reads the workbook and older files, and writes the new ones.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use anyhow::{Context, Result, anyhow, ensure};
use rust_decimal::Decimal;
use soda_core::{
    CONDITIONS, Calculation, Grid, Layout, OutputBook, OutputCell, OutputItem, OutputKind,
    OutputSheet, OutputSheets, Quarter, ServiceCodes, Value, date, price_sheet, service_sheets,
    upload_rows,
};
use soda_excel::{CellRef, CellValue, Change, NewCell, NewSheet, Workbook, new_workbook, save_new};
use soda_store::NewOutput;

use super::past::past_file;
use crate::{calculating::calculate_opened, files::file_name, sheet::sheet};

/// The sheet that gets the lines of the price reduction file.
const UPLOAD: &str = "SAP Upload ENTG";
/// The columns of the upload sheet with the condition and the amount.
const UPLOAD_ID: u32 = 2;
const UPLOAD_NET: u32 = 11;

/// A workbook opened for the outputs.
#[derive(Debug, Clone)]
pub(crate) struct OpenedBook {
    pub(crate) workbook: Workbook,
    pub(crate) book: OutputBook,
    pub(crate) calculation: Calculation,
}

/// Reads and calculates a workbook; `today` counts if it does not say which
/// quarter it is set to.
pub(crate) fn open_book(bytes: Vec<u8>, today: Quarter) -> Result<OpenedBook> {
    let workbook = Workbook::open(bytes)?;
    let (calculation, conditions) = thread::scope(|scope| {
        let conditions = scope.spawn(|| sheet(&workbook, CONDITIONS));
        let calculation = calculate_opened(&workbook);
        let failed = |_| anyhow!("reading a sheet failed unexpectedly");
        (calculation, conditions.join().map_err(failed).flatten())
    });
    let calculation = calculation?;
    let book = OutputBook::read(&OutputSheets {
        conditions: &conditions?,
        upload: &sheet(&workbook, UPLOAD)?,
        quarter: calculation.quarter.unwrap_or(today),
    })
    .context("cannot read what goes to accounting")?;
    Ok(OpenedBook {
        workbook,
        book,
        calculation,
    })
}

/// What the user wants to have written.
#[derive(Debug, Clone)]
pub(crate) struct Order {
    /// The opened workbook's file.
    pub(crate) path: PathBuf,
    pub(crate) workbook: Arc<Workbook>,
    pub(crate) book: Arc<OutputBook>,
    pub(crate) items: Vec<OutputItem>,
    pub(crate) layouts: Vec<Layout>,
    pub(crate) codes: ServiceCodes,
    pub(crate) day: u32,
}

/// A file's name in two parts and its content.
struct NewFile {
    stem: String,
    extension: String,
    bytes: Vec<u8>,
    /// What to remember of it; nothing for the workbook copy.
    output: Option<NewOutput>,
}

/// The files, ready to be written.
pub(crate) struct Prepared(Vec<NewFile>);

/// The written files.
#[derive(Debug, Clone)]
pub(crate) struct Written {
    pub(crate) files: Vec<PathBuf>,
    /// What to remember, under the names the files got.
    pub(crate) outputs: Vec<NewOutput>,
}

impl Written {
    /// Removes the files again, because the app could not remember them.
    pub(crate) fn undo(&self) {
        for file in &self.files {
            // The error that led here matters more.
            fs::remove_file(file).ok();
        }
    }
}

/// Builds the files and reads them again to make sure they bill exactly what
/// was ordered.
pub(crate) fn prepare(order: &Order) -> Result<Prepared> {
    let mut files = Vec::with_capacity(3);
    for kind in [OutputKind::PriceReduction, OutputKind::Service] {
        let items: Vec<&OutputItem> = order
            .items
            .iter()
            .filter(|item| {
                let condition = order.book.conditions.get(item.condition);
                condition.is_some_and(|condition| condition.kind == kind)
            })
            .collect();
        if items.is_empty() {
            continue;
        }
        let word = match kind {
            OutputKind::PriceReduction => "price reduction",
            OutputKind::Service => "service",
        };
        let layout = order
            .layouts
            .iter()
            .find(|layout| layout.kind == kind)
            .with_context(|| {
                format!(
                    "The app doesn't know the layout yet. Load an older {word} file under \
                     Accounting files first."
                )
            })?;
        let (sheets, name) = match kind {
            OutputKind::PriceReduction => (vec![price_sheet(&order.book, layout, &items)?], "PPR"),
            OutputKind::Service => {
                let codes = &order.codes;
                ensure!(
                    ![
                        &codes.reasons.percent,
                        &codes.reasons.fixed,
                        &codes.language
                    ]
                    .iter()
                    .any(|code| code.trim().is_empty()),
                    "Fill in the order reasons and the language under Accounting files first."
                );
                let sheets = service_sheets(&order.book, layout, codes, &items)?;
                (sheets.to_vec(), "Service")
            }
        };
        let bytes = workbook(&sheets, layout)?;
        let quarter = order.book.quarter;
        let lines: Vec<_> = items
            .iter()
            .filter_map(|item| order.book.billed(item))
            .collect();
        let expected = lines
            .iter()
            .map(|line| ((line.quarter, line.condition.clone()), line.amount))
            .collect();
        let (written, ..) = past_file(bytes.clone(), String::new(), order.day)
            .with_context(|| format!("the new {word} file cannot be read again"))?;
        let found: BTreeMap<_, _> = written
            .lines
            .into_iter()
            .map(|line| ((line.quarter, line.condition), line.amount))
            .collect();
        same(&expected, &found, word)?;
        let (year, month, day) = date(order.day).context("the date is not usable")?;
        files.push(NewFile {
            stem: format!("{}_{name}_{year:04}_{month:02}_{day:02}", quarter.year()),
            extension: "xlsx".to_owned(),
            bytes,
            output: Some(NewOutput {
                name: String::new(),
                kind,
                quarter,
                day: order.day,
                lines,
            }),
        });
        if kind == OutputKind::PriceReduction {
            let stem = order.path.file_stem().unwrap_or_default();
            let extension = order.path.extension().unwrap_or_default();
            files.push(NewFile {
                stem: format!("{} - Q{} upload", stem.to_string_lossy(), quarter.number()),
                extension: extension.to_string_lossy().into_owned(),
                bytes: upload_copy(order, &items, &expected)?,
                output: None,
            });
        }
    }
    ensure!(!files.is_empty(), "Nothing is ticked.");
    Ok(Prepared(files))
}

/// Amounts by quarter and condition.
type Amounts = BTreeMap<(Quarter, String), Decimal>;

fn same(expected: &Amounts, found: &Amounts, word: &str) -> Result<()> {
    let cent = Decimal::new(1, 2);
    let agree = |(key, amount): (&(Quarter, String), &Decimal)| {
        found
            .get(key)
            .is_some_and(|found| (found - amount).abs() <= cent)
    };
    ensure!(
        expected.len() == found.len() && expected.iter().all(agree),
        "the new {word} file does not hold the amounts it should; nothing was written"
    );
    Ok(())
}

fn workbook(sheets: &[OutputSheet], layout: &Layout) -> Result<Vec<u8>> {
    let head = u32::try_from(layout.head.len())?;
    let head_of = |name: &str| if name == layout.sheet { head } else { 0 };
    build(sheets, head_of, new_cell)
}

/// A workbook whose sheets start with these numbers of header rows, with its
/// numbers shown as amounts.
pub(crate) fn amounts_workbook(
    sheets: &[OutputSheet],
    head_of: impl Fn(&str) -> u32,
) -> Result<Vec<u8>> {
    build(sheets, head_of, |cell| match cell {
        OutputCell::Number(number) => NewCell::Amount(*number),
        other => new_cell(other),
    })
}

fn build(
    sheets: &[OutputSheet],
    head_of: impl Fn(&str) -> u32,
    new_cell: impl Fn(&OutputCell) -> NewCell,
) -> Result<Vec<u8>> {
    let rows: Vec<Vec<Vec<NewCell>>> = sheets
        .iter()
        .map(|sheet| {
            let row = |cells: &Vec<OutputCell>| cells.iter().map(&new_cell).collect();
            sheet.rows.iter().map(row).collect()
        })
        .collect();
    let sheets: Vec<_> = sheets
        .iter()
        .zip(&rows)
        .map(|(sheet, rows)| NewSheet {
            name: &sheet.name,
            head: head_of(&sheet.name),
            rows,
        })
        .collect();
    new_workbook(&sheets)
}

fn new_cell(cell: &OutputCell) -> NewCell {
    match cell {
        OutputCell::Empty => NewCell::Empty,
        OutputCell::Number(number) => NewCell::Number(*number),
        OutputCell::Text(text) => NewCell::Text(text.clone()),
        OutputCell::Day(day) => NewCell::Day(*day),
    }
}

/// The workbook with the lines of the price reduction file on its upload
/// sheet, in place of the lines it has.
fn upload_copy(order: &Order, items: &[&OutputItem], expected: &Amounts) -> Result<Vec<u8>> {
    let rows = upload_rows(&order.book, items);
    let mut cells: BTreeMap<(u32, u32), CellValue> = order
        .workbook
        .cells(UPLOAD)?
        .iter()
        .filter(|(at, _)| at.row() > 1)
        .map(|(at, _)| ((at.row(), at.column()), CellValue::Empty))
        .collect();
    for (row, line) in (2..).zip(&rows) {
        for (column, cell) in (1..).zip(line) {
            let value = match cell {
                // The upload sheet writes its days as text.
                OutputCell::Empty | OutputCell::Day(_) => continue,
                OutputCell::Number(number) => CellValue::Number(*number),
                OutputCell::Text(text) => CellValue::Text(text.clone()),
            };
            cells.insert((row, column), value);
        }
    }
    let changes = cells
        .into_iter()
        .map(|((row, column), value)| {
            Ok(Change {
                sheet: UPLOAD.to_owned(),
                cell: CellRef::new(row, column)?,
                value,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let bytes = order.workbook.with_changes(&changes)?;
    let written = Workbook::open(bytes.clone())
        .and_then(|workbook| sheet(&workbook, UPLOAD))
        .context("the workbook copy cannot be read again")?;
    let mut found = Amounts::new();
    for row in 2..=written.size().0 {
        let (Value::Text(id), Value::Text(net)) = (
            written.content(row, UPLOAD_ID).value,
            written.content(row, UPLOAD_NET).value,
        ) else {
            continue;
        };
        let net: Decimal = net.replace(',', "").parse()?;
        let key = expected.keys().find(|(quarter, condition)| {
            let short = format!("/{:02}Q{}", quarter.year() % 100, quarter.number());
            id.strip_suffix(&short) == Some(condition)
        });
        *found
            .entry(key.context("an unknown line")?.clone())
            .or_default() += net;
    }
    same(expected, &found, "upload sheet of the workbook")?;
    Ok(bytes)
}

/// Writes the files into a folder; all of them or none. A name that is taken
/// gets a number.
pub(crate) fn write_all(prepared: &Prepared, folder: &Path) -> Result<Written> {
    let mut written = Written {
        files: Vec::with_capacity(prepared.0.len()),
        outputs: Vec::new(),
    };
    for file in &prepared.0 {
        let path = free_name(folder, &file.stem, &file.extension);
        if let Err(error) = save_new(&path, &file.bytes) {
            written.undo();
            return Err(error);
        }
        if let Some(output) = &file.output {
            written.outputs.push(NewOutput {
                name: file_name(&path),
                ..output.clone()
            });
        }
        written.files.push(path);
    }
    Ok(written)
}

/// A name in the folder that no file has.
pub(crate) fn free_name(folder: &Path, stem: &str, extension: &str) -> PathBuf {
    let first = folder.join(format!("{stem}.{extension}"));
    std::iter::once(first.clone())
        .chain((2..1000).map(|number| folder.join(format!("{stem} ({number}).{extension}"))))
        .find(|path| !path.exists())
        // Saving never replaces a file, so this ends in an error.
        .unwrap_or(first)
}
