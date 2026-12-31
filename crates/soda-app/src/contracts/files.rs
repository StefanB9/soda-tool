//! Reads the workbook and the contracts.

use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

use anyhow::{Context, Result, anyhow};
use soda_core::{
    CONDITIONS, Contract, ContractBook, ContractPage, EntryBook, read_contract_book,
    read_contracts, read_entry_book, read_workbook_year,
};
use soda_excel::Workbook;

use crate::{
    files::file_name,
    sheet::{known_suppliers, sheet},
    years::read_years,
};

/// The sheet with the manual figures.
const FIGURES: &str = "Manual Entries";
/// How many PDFs are read at the same time.
const AT_ONCE: usize = 4;

/// A contract's file, or one of the tables with conditions in it.
#[derive(Debug, Clone)]
pub(crate) struct ContractFile {
    /// Its name, with the number of the table if there are several.
    pub(crate) name: String,
    /// The contract, or why it cannot be read.
    pub(crate) contract: Result<Contract, String>,
}

/// A workbook next to contracts.
#[derive(Debug, Clone)]
struct ConditionBook {
    year: u16,
    book: ContractBook,
    entries: Result<EntryBook, String>,
}

/// The opened files.
#[derive(Debug, Clone)]
pub(crate) struct OpenedContracts {
    /// The workbook's year; 0 if that cannot be read.
    pub(crate) year: u16,
    /// The workbook's conditions.
    pub(crate) book: ContractBook,
    /// The contracts.
    pub(crate) files: Vec<ContractFile>,
    /// What new conditions need, or why they cannot be entered.
    pub(crate) entries: Result<EntryBook, String>,
    /// The same contracts next to the workbook of the year before.
    pub(crate) last: Option<Box<Self>>,
}

/// Opens one or two workbooks and contracts; `pages` gives the text of a PDF.
pub(crate) fn open_contracts(
    workbooks: &[PathBuf],
    contracts: &[PathBuf],
    pages: impl Fn(&Path) -> Result<Vec<ContractPage>> + Sync,
) -> Result<OpenedContracts> {
    let mut books = read_years(
        workbooks,
        |path| read_book(path).with_context(|| format!("cannot use {}", path.display())),
        |book| book.year,
    )?;
    books.sort_by_key(|book| book.year);
    let read = |path: &PathBuf| -> Vec<ContractFile> {
        let name = file_name(path);
        let contracts = match pages(path) {
            Ok(pages) => read_contracts(&pages)
                .into_iter()
                .map(|contract| contract.map_err(|error| error.to_string()))
                .collect(),
            Err(error) => vec![Err(format!("{error:#}"))],
        };
        let count = contracts.len();
        let contracts = (1..).zip(contracts);
        contracts
            .map(|(number, contract)| ContractFile {
                name: if count > 1 {
                    format!("{name} ({number} of {count})")
                } else {
                    name.clone()
                },
                contract,
            })
            .collect()
    };
    let mut files = Vec::with_capacity(contracts.len());
    for some in contracts.chunks(AT_ONCE) {
        let read = thread::scope(|scope| -> Result<Vec<_>> {
            let threads: Vec<_> = some.iter().map(|path| scope.spawn(|| read(path))).collect();
            let failed = |_| anyhow!("reading a contract failed unexpectedly");
            threads
                .into_iter()
                .map(|thread| thread.join().map_err(failed))
                .collect()
        })?;
        files.extend(read.into_iter().flatten());
    }
    let mut opened = None;
    for own in books {
        opened = Some(OpenedContracts {
            year: own.year,
            book: own.book,
            files: files.clone(),
            entries: own.entries,
            last: opened.map(Box::new),
        });
    }
    opened.context("no workbook was chosen")
}

fn read_book(path: &Path) -> Result<ConditionBook> {
    let bytes = fs::read(path).context("cannot read the file")?;
    let workbook = Workbook::open(bytes)?;
    let conditions = sheet(&workbook, CONDITIONS)?;
    let entries =
        sheet(&workbook, FIGURES).and_then(|figures| Ok(read_entry_book(&conditions, &figures)?));
    let book = read_contract_book(&conditions)?;
    let known = known_suppliers(&workbook);
    let book = book.with_suppliers(&known);
    // The contracts can be checked anyway.
    let entries = entries
        .map(|entries| entries.with_suppliers(known))
        .map_err(|error| format!("{error:#}"));
    Ok(ConditionBook {
        year: read_workbook_year(&conditions).unwrap_or_default(),
        book,
        entries,
    })
}

/// Builds files for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use anyhow::{Context, Result};
    use rust_xlsxwriter::Workbook as Writer;
    use soda_core::{ContractCell, ContractLine, ContractPage};

    pub(crate) use self::pdf::pdf;
    use crate::book::test_support::fill;

    #[path = "../../../../tests/support/pdf.rs"]
    mod pdf;

    /// A contract with Acme.
    pub(crate) const CONTRACT: &str = "\
0 | 32 This renewal relates to the Annual Agreement signed with Acme Ltd. on 14.03.2020
20 | 32 Conditions I (on-invoice discounts)
30 | 32 Range | 323 All
40 | 32 Base (Price list) | 321 2026
50 | 32 Currency | 323 EUR
60 | 32 Conditions III (off-invoice discounts)
70 | 32 Marketing\u{b2} | 215 Quarterly payment | 320 9.00%
80 | 32 Promotion\u{b9} | 215 Quarterly payment | 320 2.00%
90 | 32 Data\u{b2} | 215 Quarterly payment | 320 1.00%
100 | 32 Net III = Net Total | 320 84.00%
110 | 32 Footnotes
120 | 32 1) Considered as purchase price reduction. The supplier issues a credit note.
130 | 32 2) Considered as service. We issue an invoice.
140 | 32 Other conditions
150 | 32 Growth bonus - For small packs 4% are agreed.
170 | 32 III. Term of the Agreement
180 | 32 Valid from 01.01.2026 until 31.12.2026. It shall automatically be extended.";

    /// A supplementary agreement with Acme.
    pub(crate) fn supplement(number: u8, title: &str, date: &str) -> String {
        format!(
            "\
50 | 42 Supplementary Agreement No. {number}
60 | 42 I. Parties to the Agreement
70 | 49 Acme Ltd. | 313 Shop AG
80 | 49 - in the following \"Supplier\" | 313 VAT 123
90 | 42 II. Terms and conditions
100 | 48 Title | 222 {title}
110 | 48 Description | 222 The parties agree on 12.500 EUR.
120 | 48 Invoicing (please mark with \"x\") | 222 [ x ] Service (via invoice)
130 | 222 [ ] Purchase Price Reduction | 379 (via credit note)
140 | 48 Invoice Date | 222 {date}
150 | 48 Net Invoice Amount | 222 12.500,00 EUR
160 | 48 Additional comments | 222 none
170 | 42 III. Signatures"
        )
    }

    /// An agreement with Acme whose annex has two conditions.
    pub(crate) const ANNEX: &str = "\
50 | 42 Supplementary Agreement No. 3B
60 | 42 I. Parties to the Agreement
70 | 49 Acme Ltd. | 313 Shop AG
80 | 49 - in the following \"Supplier\" | 313 VAT 123
90 | 42 II. Terms and conditions
100 | 48 Title | 222 Additional support
110 | 48 Description | 222 For the period 01.01.2026 - 31.12.2026
120 | 48 Invoice Date | 222 See Annex 1
130 | 48 Net Invoice Amount | 222 See Annex 1
140 | 42 III. Signatures

50 | 42 Annex 1 - Additional terms
70 | 84 Condition | 177 Net Invoice | 407 Payment Details | 507 Invoicing
85 | 184 Amount
110 | 48 Shelf fee | 177 65.000 EUR | 407 Quarterly Invoicing | 507 Service
150 | 48 Fair fee | 177 5.000 EUR | 407 Quarterly Invoicing | 507 Service";

    /// The text of a PDF, read without another process.
    pub(crate) fn pages(path: &std::path::Path) -> Result<Vec<ContractPage>> {
        let pages = soda_pdf::read(&std::fs::read(path).context("cannot read the file")?)?;
        let lines = |page: soda_pdf::Page| {
            let lines = page.lines.into_iter().map(|line| ContractLine {
                top: line.top,
                cells: line
                    .cells
                    .into_iter()
                    .map(|cell| ContractCell {
                        left: cell.left,
                        right: cell.right,
                        text: cell.text,
                    })
                    .collect(),
            });
            lines.collect()
        };
        Ok(pages
            .into_iter()
            .map(|page| ContractPage { lines: lines(page) })
            .collect())
    }

    /// A workbook with Acme's quarterly services: number, description and
    /// share.
    pub(crate) fn contract_book(rows: &[[&str; 3]]) -> Result<Vec<u8>> {
        const HEAD: [&str; 15] = [
            "Condition ID",
            "Description (on JV)",
            "Discount level 1",
            "Supplier (manual)",
            "Identifier (for match only)",
            "Currency (manual)",
            "Invoicing",
            "Considered as…",
            "Validity",
            "status of agreement (categorisation)",
            "Condition to be not considered",
            "Levels in € / %",
            "Interpolation",
            "Discount in € / %",
            "Growth level 1",
        ];
        let rows: Vec<Vec<&str>> = rows
            .iter()
            .map(|own| {
                let same = [
                    "Acme",
                    "Total",
                    "EUR",
                    "quarterly",
                    "Service",
                    "permanent",
                    "certain",
                    "",
                    "in €",
                    "no",
                    "in %",
                    "0",
                ];
                own.iter().copied().chain(same).collect()
            })
            .collect();
        let mut lines: Vec<&[&str]> = vec![&HEAD];
        lines.extend(rows.iter().map(Vec::as_slice));
        let mut writer = Writer::new();
        fill(
            writer.add_worksheet().set_name("Combined - Details")?,
            0,
            &lines,
        )?;
        Ok(writer.save_to_buffer()?)
    }
}

#[cfg(test)]
mod tests {
    use super::{test_support::*, *};
    use crate::book::test_support::TempDir;

    #[test]
    fn test_open_contracts_keeps_going_after_a_file_it_cannot_read() -> Result<()> {
        let dir = TempDir::new("open-contracts")?;
        let book = dir.file("book.xlsx", &contract_book(&[["W-1", "Data", "0.01"]])?)?;
        let good = dir.file("good.pdf", &pdf(CONTRACT)?)?;
        let empty = dir.file("scan.pdf", &pdf("")?)?;
        let broken = dir.file("broken.pdf", b"no PDF")?;
        let opened = open_contracts(std::slice::from_ref(&book), &[good, empty, broken], pages)?;
        assert_eq!(opened.book.rows.len(), 1);
        let names: Vec<_> = opened.files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["good.pdf", "scan.pdf", "broken.pdf"]);
        let terms: Vec<_> = opened
            .files
            .iter()
            .map(|file| {
                file.contract
                    .as_ref()
                    .ok()
                    .map(|contract| contract.terms.len())
            })
            .collect();
        assert_eq!(terms, [Some(3), None, None]);
        Ok(())
    }

    #[test]
    fn test_open_contracts_shows_every_table_of_a_file() -> Result<()> {
        let dir = TempDir::new("two-tables")?;
        let book = dir.file("book.xlsx", &contract_book(&[["W-1", "Data", "0.01"]])?)?;
        let one = dir.file("one.pdf", &pdf(CONTRACT)?)?;
        let read = |path: &Path| {
            let own = pages(path)?;
            Ok([own.clone(), own].concat())
        };
        let opened = open_contracts(std::slice::from_ref(&book), &[one], read)?;
        let names: Vec<_> = opened.files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["one.pdf (1 of 2)", "one.pdf (2 of 2)"]);
        assert!(opened.files.iter().all(|file| file.contract.is_ok()));
        Ok(())
    }

    #[test]
    fn test_open_contracts_needs_the_workbook() {
        let opened = open_contracts(&["no such file.xlsx".into()], &[], pages);
        assert!(opened.is_err());
    }
}
