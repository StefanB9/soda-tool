//! Reads the user's files and writes the filled copy.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use soda_core::{
    Calculation, Check, Decision, NewFigure, Quarter, QueryResult, RowKey, SupplierChoices,
};
use soda_excel::{Results, Workbook};

use crate::{
    accruals::files::{OpenedAccruals, open_accruals},
    book::{Book, read_report},
    calculating::calculate_workbook,
    checking::check_workbook,
    outputs::files::{OpenedBook, open_book},
    reports::{ReportFile, ReportReview},
    session::Session,
    sources::{SourceLine, SourcePaths},
};

/// The files the user chose.
#[derive(Debug, Clone, Default)]
pub(crate) struct Chosen {
    /// The workbook copy.
    pub(crate) workbook: PathBuf,
    /// The query's result.
    pub(crate) result: Option<PathBuf>,
    /// The suppliers' reports.
    pub(crate) reports: Vec<PathBuf>,
}

/// What the database remembers.
#[derive(Debug, Clone, Default)]
pub(crate) struct Saved {
    /// The rules of the autoshipment rows.
    pub(crate) decisions: BTreeMap<RowKey, Decision>,
    /// The choices for supplier reports.
    pub(crate) choices: SupplierChoices,
}

/// The files' contents, ready for the review.
#[derive(Debug, Clone)]
pub(crate) struct Loaded {
    /// The workbook's file.
    pub(crate) path: PathBuf,
    /// The workbook.
    pub(crate) book: Book,
    /// The review of the query's result.
    pub(crate) session: Option<Session>,
    /// The review of the reports.
    pub(crate) reports: Option<ReportReview>,
    /// The quarters with figures.
    pub(crate) quarters: Vec<Quarter>,
    /// The quarter shown first.
    pub(crate) quarter: Quarter,
}

/// Reads all files and compares them with the workbook.
pub(crate) fn load(chosen: &Chosen, saved: Saved) -> Result<Loaded> {
    let cannot_use = |path: &Path| format!("cannot use {}", path.display());
    let book = Book::open(read(&chosen.workbook)?).with_context(|| cannot_use(&chosen.workbook))?;
    let query = chosen
        .result
        .as_deref()
        .map(|path| QueryResult::parse(&decode(read(path)?)).with_context(|| cannot_use(path)))
        .transpose()?;
    let files = chosen
        .reports
        .iter()
        .map(|path| {
            Ok(ReportFile {
                name: file_name(path),
                report: read_report(read(path)?).with_context(|| cannot_use(path))?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    for (index, file) in files.iter().enumerate() {
        let twin = files
            .iter()
            .take(index)
            .find(|other| other.report.key() == file.report.key());
        if let Some(twin) = twin {
            bail!(
                "{} and {} are reports of the same kind, so their figures could count twice. \
                 Choose only one of them.",
                twin.name,
                file.name
            );
        }
    }
    let covered: Vec<BTreeSet<Quarter>> = query
        .iter()
        .map(|query| query.quarters().into_iter().collect())
        .chain(files.iter().map(|file| {
            let lines = file.report.lines.iter();
            lines
                .filter_map(|line| Quarter::of_month(file.report.year, line.month))
                .collect()
        }))
        .collect();
    // The query is often ahead of the reports: start where all have figures.
    let last = covered
        .iter()
        .filter_map(|quarters| quarters.last())
        .min()
        .copied()
        .context("the files have no figures")?;
    let quarters: BTreeSet<Quarter> = covered.into_iter().flatten().collect();
    let session = query.map(|query| {
        let (rows, rates) = (book.rows().to_vec(), book.rates().clone());
        Session::new(rows, rates, query, &saved.decisions, last)
    });
    let reports = if files.is_empty() {
        None
    } else {
        let sheets = book
            .supplier_sheets()
            .with_context(|| cannot_use(&chosen.workbook))?;
        Some(ReportReview::new(sheets, files, saved.choices, last))
    };
    // The workbook covers one year.
    let quarters = quarters
        .into_iter()
        .filter(|quarter| quarter.year() == last.year())
        .collect();
    Ok(Loaded {
        path: chosen.workbook.clone(),
        book,
        session,
        reports,
        quarters,
        quarter: last,
    })
}

/// A checked workbook.
#[derive(Debug, Clone)]
pub(crate) struct Checked {
    /// The workbook's file.
    pub(crate) path: PathBuf,
    /// What was found.
    pub(crate) check: Check,
    /// How the comparison with the source files went.
    pub(crate) sources: Vec<SourceLine>,
}

/// Checks the workbook in a file.
pub(crate) fn check(path: PathBuf, sources: &SourcePaths) -> Result<Checked> {
    let (check, sources) = calculated(&path)
        .and_then(|bytes| check_workbook(bytes, sources))
        .with_context(|| format!("cannot use {}", path.display()))?;
    Ok(Checked {
        path,
        check,
        sources,
    })
}

/// A workbook whose conditions were calculated.
#[derive(Debug, Clone)]
pub(crate) struct CalculatedBook {
    /// The workbook's file.
    pub(crate) path: PathBuf,
    /// Its conditions.
    pub(crate) calculation: Calculation,
}

/// Calculates the conditions of the workbook in a file.
pub(crate) fn calculate(path: PathBuf) -> Result<CalculatedBook> {
    let calculation = calculated(&path)
        .and_then(calculate_workbook)
        .with_context(|| format!("cannot use {}", path.display()))?;
    Ok(CalculatedBook { path, calculation })
}

/// Reads what goes to accounting from the workbook in a file.
pub(crate) fn outputs(path: &Path, today: Quarter) -> Result<OpenedBook> {
    calculated(path)
        .and_then(|bytes| open_book(bytes, today))
        .with_context(|| format!("cannot use {}", path.display()))
}

/// Reads what is accrued from the workbook in a file.
pub(crate) fn accruals(path: &Path, today: Quarter) -> Result<OpenedAccruals> {
    calculated(path)
        .and_then(|bytes| open_accruals(bytes, today))
        .with_context(|| format!("cannot use {}", path.display()))
}

/// A file's name without its folder.
pub(crate) fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Writes a filled copy of `source`'s workbook to `target`, which must be
/// another file.
pub(crate) fn save(
    book: &Book,
    source: &Path,
    target: &Path,
    figures: &[(u32, u32, NewFigure)],
) -> Result<()> {
    let same = match (fs::canonicalize(source), fs::canonicalize(target)) {
        (Ok(source), Ok(target)) => source == target,
        // A target that does not exist yet is another file.
        _ => source == target,
    };
    ensure!(
        !same,
        "choose another name: the opened workbook stays as it is"
    );
    let bytes = book.filled(figures)?;
    // A failure halfway must not leave a broken workbook under the name.
    let mut partial = target.as_os_str().to_owned();
    partial.push(".part");
    let partial = PathBuf::from(partial);
    fs::write(&partial, bytes).with_context(|| format!("cannot write {}", partial.display()))?;
    fs::rename(&partial, target).with_context(|| {
        format!(
            "cannot write {}; is it open in Excel? The filled copy is in {}",
            target.display(),
            partial.display()
        )
    })
}

/// A name for the filled copy, next to `source`'s.
pub(crate) fn copy_name(source: &Path, quarter: Quarter) -> String {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let extension = source.extension().unwrap_or_default().to_string_lossy();
    format!("{stem} - Q{} filled.{extension}", quarter.number())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

/// What to do about results that are not up to date.
pub(crate) const RECALCULATE: &str = "Open it in Excel, wait until \"Calculate\" is gone from the \
                                      status bar, save it and load it again.";

/// The bytes of a workbook whose results can be used.
fn calculated(path: &Path) -> Result<Vec<u8>> {
    let bytes = read(path)?;
    ensure!(
        Workbook::open(bytes.clone())?.results()? != Results::Stale,
        "Excel has not calculated this copy since the app filled it, so its results are old. \
         {RECALCULATE}"
    );
    Ok(bytes)
}

/// How far the results of some workbooks can be trusted: the worst counts.
pub(crate) fn results(paths: &[PathBuf]) -> Result<Results> {
    let mut worst = Results::Current;
    for path in paths {
        let own = read(path)
            .and_then(Workbook::open)
            .and_then(|workbook| workbook.results())
            .with_context(|| format!("cannot use {}", path.display()))?;
        worst = worst.max(own);
    }
    Ok(worst)
}

/// The text of a CSV file: UTF-8, or else the older Windows encoding, whose
/// letters have the same numbers in Unicode.
fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::test_support::{TempDir, report_book, report_file, workbook};

    const ROW: [&str; 8] = [
        "1",
        "Acme",
        "Autoship - Sales Price",
        "",
        "100",
        "",
        "",
        "EUR",
    ];
    const QUERY: &str = "manufacturer,supplier,quarter,sales,list,net1
ACME,ACME,2026-04-01,100,110,90
ACME,ACME,2026-07-01,150,160,140
";

    fn chosen(workbook: &Path, result: Option<&Path>, reports: &[&Path]) -> Chosen {
        Chosen {
            workbook: workbook.to_owned(),
            result: result.map(Path::to_owned),
            reports: reports.iter().map(|path| path.to_path_buf()).collect(),
        }
    }

    fn problem(chosen: &Chosen) -> String {
        load(chosen, Saved::default())
            .err()
            .map_or_else(String::new, |error| format!("{error:#}"))
    }

    #[test]
    fn test_load_reviews_the_latest_quarter() -> Result<()> {
        let dir = TempDir::new("load")?;
        let book = dir.file("book.xlsx", &workbook(&[ROW])?)?;
        let result = dir.file("result.csv", QUERY.as_bytes())?;
        let loaded = load(&chosen(&book, Some(&result), &[]), Saved::default())?;
        assert_eq!(loaded.path, book);
        assert_eq!(loaded.quarters.len(), 2);
        assert!(loaded.reports.is_none());
        let session = loaded.session.context("no session")?;
        assert_eq!(Some(session.quarter()), Quarter::new(2026, 3));
        assert_eq!(session.rows().len(), 1);
        let empty = dir.file("empty.csv", QUERY.lines().next().unwrap_or("").as_bytes())?;
        assert_ne!(problem(&chosen(&book, Some(&empty), &[])), "");
        let error = problem(&chosen(&dir.path().join("none"), Some(&result), &[]));
        assert!(error.starts_with("cannot read"), "{error}");
        Ok(())
    }

    #[test]
    fn test_load_reviews_reports_without_a_query() -> Result<()> {
        let dir = TempDir::new("load-reports")?;
        let book = dir.file("book.xlsx", &report_book()?)?;
        let report = dir.file("bolt.xlsx", &report_file("")?)?;
        let loaded = load(&chosen(&book, None, &[&report]), Saved::default())?;
        assert!(loaded.session.is_none());
        let reports = loaded.reports.context("no reports")?;
        assert_eq!(Some(reports.quarter()), Quarter::new(2026, 3));
        assert_eq!(loaded.quarters.len(), 2);
        let later = format!("{QUERY}ACME,ACME,2026-10-01,5,5,5\n");
        let later = dir.file("later.csv", later.as_bytes())?;
        let both = load(&chosen(&book, Some(&later), &[&report]), Saved::default())?;
        let q3 = Quarter::new(2026, 3);
        assert_eq!(Some(both.quarter), q3, "the report ends there");
        assert_eq!(both.session.map(|session| session.quarter()), q3);
        assert_eq!(both.quarters.len(), 3);
        let twin = dir.file("bolt again.xlsx", &report_file("")?)?;
        let error = problem(&chosen(&book, None, &[&report, &twin]));
        assert!(error.contains("bolt.xlsx and bolt again.xlsx"), "{error}");
        let error = problem(&chosen(&book, None, &[&book]));
        assert!(error.contains("doesn't know this kind"), "{error}");
        let plain = dir.file("plain.xlsx", &workbook(&[ROW])?)?;
        let error = problem(&chosen(&plain, None, &[&report]));
        assert!(error.contains("plain.xlsx"), "{error}");
        Ok(())
    }

    #[test]
    fn test_save_writes_a_copy_and_never_the_source() -> Result<()> {
        let dir = TempDir::new("save")?;
        let bytes = workbook(&[ROW])?;
        let source = dir.file("book.xlsx", &bytes)?;
        let book = Book::open(bytes.clone())?;
        let quarter = Quarter::new(2026, 3).context("Q3")?;
        let figures = [(
            7,
            book.quarter_column(quarter),
            NewFigure::Number(150.into()),
        )];
        assert!(save(&book, &source, &source, &figures).is_err());
        let target = dir.path().join(copy_name(&source, quarter));
        save(&book, &source, &target, &figures)?;
        assert_eq!(fs::read(&source)?, bytes);
        let filled = Book::open(fs::read(&target)?)?;
        let amount = filled
            .rows()
            .first()
            .and_then(|row| row.figure(quarter).amount());
        assert_eq!(amount, Some(150.into()));
        assert_eq!(fs::read_dir(dir.path())?.count(), 2, "no partial file");
        Ok(())
    }

    #[test]
    fn test_copy_name_keeps_the_extension() -> Result<()> {
        let quarter = Quarter::new(2026, 4).context("Q4")?;
        let name = copy_name(Path::new("folder/book.v2.xlsm"), quarter);
        assert_eq!(name, "book.v2 - Q4 filled.xlsm");
        Ok(())
    }

    #[test]
    fn test_decode_reads_utf8_and_windows_text() {
        assert_eq!(decode("Müller".as_bytes().to_vec()), "Müller");
        assert_eq!(decode(b"M\xfcller".to_vec()), "Müller");
    }
}
