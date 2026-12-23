//! Reads the user's files and writes the filled copy.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use soda_core::{Decision, NewFigure, Quarter, QueryResult, RowKey};

use crate::{book::Book, session::Session};

/// A workbook and a query result, ready for the review.
#[derive(Debug, Clone)]
pub(crate) struct Loaded {
    /// The workbook's file.
    pub(crate) path: PathBuf,
    /// The workbook.
    pub(crate) book: Book,
    /// The review of the query's latest quarter.
    pub(crate) session: Session,
}

/// Reads both files and compares them.
pub(crate) fn load(
    workbook: &Path,
    result: &Path,
    saved: &BTreeMap<RowKey, Decision>,
) -> Result<Loaded> {
    let book = Book::open(read(workbook)?)
        .with_context(|| format!("cannot use {}", workbook.display()))?;
    let query = QueryResult::parse(&decode(read(result)?))
        .with_context(|| format!("cannot use {}", result.display()))?;
    let quarter = query
        .quarters()
        .last()
        .copied()
        .with_context(|| format!("{} has no figures", result.display()))?;
    let session = Session::new(
        book.rows().to_vec(),
        book.rates().clone(),
        query,
        saved,
        quarter,
    );
    Ok(Loaded {
        path: workbook.to_owned(),
        book,
        session,
    })
}

/// Writes a filled copy of `source`'s workbook to `target`, which must be
/// another file.
pub(crate) fn save(
    book: &Book,
    source: &Path,
    target: &Path,
    quarter: Quarter,
    figures: &[(u32, NewFigure)],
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
    let bytes = book.filled(quarter, figures)?;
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

/// The text of a CSV file: UTF-8, or else the older Windows encoding, whose
/// letters have the same numbers in Unicode.
fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::test_support::{TempDir, workbook};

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

    #[test]
    fn test_load_reviews_the_latest_quarter() -> Result<()> {
        let dir = TempDir::new("load")?;
        let book = dir.file("book.xlsx", &workbook(&[ROW])?)?;
        let result = dir.file("result.csv", QUERY.as_bytes())?;
        let loaded = load(&book, &result, &BTreeMap::new())?;
        assert_eq!(loaded.path, book);
        assert_eq!(Some(loaded.session.quarter()), Quarter::new(2026, 3));
        assert_eq!(loaded.session.rows().len(), 1);
        let empty = dir.file("empty.csv", QUERY.lines().next().unwrap_or("").as_bytes())?;
        assert!(load(&book, &empty, &BTreeMap::new()).is_err());
        let error = load(&dir.path().join("none"), &result, &BTreeMap::new()).err();
        let error = error.map_or_else(String::new, |error| format!("{error:#}"));
        assert!(error.starts_with("cannot read"), "{error}");
        Ok(())
    }

    #[test]
    fn test_save_writes_a_copy_and_never_the_source() -> Result<()> {
        let dir = TempDir::new("save")?;
        let bytes = workbook(&[ROW])?;
        let source = dir.file("book.xlsx", &bytes)?;
        let book = Book::open(bytes.clone())?;
        let quarter = Quarter::new(2026, 3).context("Q3")?;
        let figures = [(7, NewFigure::Number(150.into()))];
        assert!(save(&book, &source, &source, quarter, &figures).is_err());
        let target = dir.path().join(copy_name(&source, quarter));
        save(&book, &source, &target, quarter, &figures)?;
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
