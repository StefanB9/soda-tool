//! The files that the workbook's queries read.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    thread,
};

use anyhow::{Context, Result, anyhow, ensure};
use soda_core::{Data, Finding, Quarter, compare_source, has_weights};
use soda_excel::Workbook;

use crate::{
    files::file_name,
    sheet::{Sheet, sheet},
};

/// The chosen files by the sheet that is read from them.
pub(crate) type SourcePaths = BTreeMap<String, PathBuf>;

/// How the comparison with a source went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SourceState {
    /// Its file was not chosen yet.
    NotChosen,
    /// It was compared.
    Compared,
    /// It could not be compared.
    Failed(String),
}

/// The source of some data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceLine {
    /// The data.
    pub(crate) data: Data,
    /// How the comparison went.
    pub(crate) state: SourceState,
}

/// The sheets read from the chosen files, or why that failed.
pub(crate) struct SourceSheets(BTreeMap<String, Result<Sheet>>);

impl SourceSheets {
    /// Reads all files at the same time.
    pub(crate) fn read(paths: &SourcePaths) -> Self {
        let mut files: BTreeMap<&Path, Vec<&String>> = BTreeMap::new();
        for (sheet, path) in paths {
            files.entry(path).or_default().push(sheet);
        }
        let read = thread::scope(|scope| {
            let running: Vec<_> = files
                .iter()
                .map(|(path, sheets)| (sheets, scope.spawn(|| read_sheets(path, sheets))))
                .collect();
            running
                .into_iter()
                .flat_map(|(sheets, thread)| {
                    let read = thread.join().unwrap_or_else(|_| {
                        let failed = || anyhow!("reading the file failed unexpectedly");
                        sheets.iter().map(|_| Err(failed())).collect()
                    });
                    sheets.iter().map(ToString::to_string).zip(read)
                })
                .collect()
        });
        Self(read)
    }

    /// Compares the workbook's sheets; adds what differs to `findings`.
    pub(crate) fn compare(
        &self,
        sheets: &[(&str, Sheet)],
        quarter: Option<Quarter>,
        findings: &mut Vec<Finding>,
    ) -> Vec<SourceLine> {
        let mut state = |data: Data| {
            let source = match self.0.get(data.source_sheet()) {
                None => return SourceState::NotChosen,
                Some(Err(error)) => return SourceState::Failed(format!("{error:#}")),
                Some(Ok(source)) => source,
            };
            match compare(data, sheets, source, quarter) {
                Ok(found) => {
                    findings.extend(found);
                    SourceState::Compared
                }
                Err(error) => SourceState::Failed(format!("{error:#}")),
            }
        };
        Data::ALL
            .into_iter()
            .map(|data| SourceLine {
                data,
                state: state(data),
            })
            .collect()
    }
}

fn compare(
    data: Data,
    sheets: &[(&str, Sheet)],
    source: &Sheet,
    quarter: Option<Quarter>,
) -> Result<Vec<Finding>> {
    let (name, sheet) = sheets
        .iter()
        .find(|(name, sheet)| match data.sheet() {
            Some(wanted) => *name == wanted,
            None => has_weights(sheet),
        })
        .context("the workbook has no sheet with this data")?;
    let quarter = quarter.context("the workbook is not set to a quarter")?;
    Ok(compare_source(data, (name, sheet), source, quarter)?)
}

/// Reads some of a file's sheets, each on its own thread.
fn read_sheets(path: &Path, sheets: &[&String]) -> Vec<Result<Sheet>> {
    let workbook = match open(path) {
        Ok(workbook) => workbook,
        Err(error) => {
            let why = format!("{error:#}");
            return sheets.iter().map(|_| Err(anyhow!(why.clone()))).collect();
        }
    };
    thread::scope(|scope| {
        let running: Vec<_> = sheets
            .iter()
            .map(|name| scope.spawn(|| sheet(&workbook, name)))
            .collect();
        running
            .into_iter()
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|_| Err(anyhow!("reading a sheet failed unexpectedly")))
                    .with_context(|| format!("cannot use {}", path.display()))
            })
            .collect()
    })
}

fn open(path: &Path) -> Result<Workbook> {
    fs::read(path)
        .context("the file cannot be read")
        .and_then(Workbook::open)
        .with_context(|| format!("cannot use {}", path.display()))
}

/// The sheets with data that a file has.
pub(crate) fn provided(path: &Path) -> Result<BTreeSet<&'static str>> {
    let workbook = open(path)?;
    let sheets: BTreeSet<_> = Data::ALL
        .into_iter()
        .map(Data::source_sheet)
        .filter(|wanted| workbook.sheet_names().any(|name| name == *wanted))
        .collect();
    ensure!(
        !sheets.is_empty(),
        "{} has none of the sheets that the workbook reads",
        file_name(path)
    );
    Ok(sheets)
}

/// Builds source files for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use anyhow::Result;
    use rust_xlsxwriter::Workbook as Writer;

    use crate::book::test_support::fill;

    /// The volumes of `check_book`, where Acme bought for 100 in September.
    pub(crate) fn volume_file(september: &str) -> Result<Vec<u8>> {
        let mut writer = Writer::new();
        let sheet = writer.add_worksheet().set_name("Supplier-Data-Liste")?;
        fill(
            sheet,
            0,
            &[
                &["Supplier (manual)", "Contractor", "PV Sep 26"],
                &["Acme", "X", september],
            ],
        )?;
        Ok(writer.save_to_buffer()?)
    }
}

#[cfg(test)]
mod tests {
    use super::{test_support::volume_file, *};
    use crate::{
        book::test_support::TempDir,
        checking::{check_workbook, test_support::check_book},
    };

    #[test]
    fn test_compare_finds_a_sheet_older_than_its_file() -> Result<()> {
        let dir = TempDir::new("sources")?;
        for (september, differs) in [("100", false), ("120", true)] {
            let path = dir.file("volumes.xlsx", &volume_file(september)?)?;
            let paths = provided(&path)?
                .into_iter()
                .map(|sheet| (sheet.to_owned(), path.clone()))
                .collect();
            let (check, lines) = check_workbook(check_book(&[])?, &paths)?;
            let found = check
                .findings
                .iter()
                .any(|finding| finding.key() == "outdated|Volumes|closed");
            assert_eq!(found, differs, "{september}");
            let states: Vec<_> = lines.iter().map(|line| (line.data, &line.state)).collect();
            assert_eq!(states.len(), Data::ALL.len());
            assert!(states.contains(&(Data::Volumes, &SourceState::Compared)));
            assert!(states.contains(&(Data::Talks, &SourceState::NotChosen)));
            let estimates = lines.iter().find(|line| line.data == Data::Estimates);
            let state = estimates.map(|line| &line.state);
            assert!(
                matches!(state, Some(SourceState::Failed(why)) if why.contains("YE (est.)")),
                "{state:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn test_compare_goes_on_without_a_moved_file() -> Result<()> {
        let paths = [("Net Sales".to_owned(), PathBuf::from("gone.xlsx"))].into();
        let (_, lines) = check_workbook(check_book(&[])?, &paths)?;
        let growth = lines.iter().find(|line| line.data == Data::Growth);
        let state = growth.map(|line| &line.state);
        assert!(
            matches!(state, Some(SourceState::Failed(why)) if why.contains("gone.xlsx")),
            "{state:?}"
        );
        Ok(())
    }

    #[test]
    fn test_provided_refuses_other_files() -> Result<()> {
        let dir = TempDir::new("provided")?;
        let volumes = dir.file("volumes.xlsx", &volume_file("1")?)?;
        assert_eq!(provided(&volumes)?, ["Supplier-Data-Liste"].into());
        let other = dir.file("other.xlsx", &check_book(&[])?)?;
        let error = provided(&other).err().map(|error| format!("{error:#}"));
        assert!(error.is_some_and(|error| error.contains("other.xlsx")));
        Ok(())
    }
}
