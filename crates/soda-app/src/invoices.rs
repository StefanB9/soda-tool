//! What is invoiced: the SAP postings that were loaded last, and the split
//! conditions.

use std::{collections::HashMap, fs, path::Path};

use anyhow::{Context, Result};
use soda_core::{Billed, Calculation, OutputBook, Postings, Quarter, SplitLink, follow_links};
use soda_excel::Workbook;
use soda_store::{SapFile, Store};

use crate::{files::file_name, sheet::Sheet, text};

/// Reads the file with the SAP postings.
pub(crate) fn read_postings(path: &Path) -> Result<SapFile> {
    let name = file_name(path);
    let read = || {
        let workbook = Workbook::open(fs::read(path)?)?;
        for sheet in workbook.sheet_names() {
            let sheet = Sheet::new(workbook.cells(sheet)?);
            // The other sheets are evaluations.
            if Postings::is_sheet(&sheet) {
                let mut postings = Postings::read(&sheet)?;
                // Numbers of earlier years stay taken.
                for text in workbook.pivot_memory()? {
                    postings.add_numbers(&text);
                }
                return Ok(postings);
            }
        }
        anyhow::bail!("no sheet has a column \"Document Header Text\"")
    };
    let postings = read().with_context(|| format!("cannot read the SAP postings in {name}"))?;
    Ok(SapFile { name, postings })
}

/// Where the invoiced amounts come from.
#[derive(Debug, Clone, Default)]
pub(crate) struct Invoices {
    /// Without a file the workbook's amounts count.
    pub(crate) file: Option<SapFile>,
    pub(crate) links: Vec<SplitLink>,
}

impl Invoices {
    /// What the database knows.
    pub(crate) fn read(store: &Store) -> Result<Self> {
        Ok(Self {
            file: store.sap()?,
            links: store.split_links()?,
        })
    }

    /// The same with what was posted by the end of a day only.
    pub(crate) fn until(&self, day: u32) -> Self {
        Self {
            file: self.file.as_ref().map(|file| SapFile {
                name: file.name.clone(),
                postings: file.postings.until(day),
            }),
            links: self.links.clone(),
        }
    }

    /// The condition that invoices with this number count for.
    pub(crate) fn counts_for<'a>(&'a self, id: &'a str, quarter: Quarter) -> &'a str {
        self.links
            .iter()
            .find(|link| link.from == id && link.quarter == quarter)
            .map_or(id, |link| &link.to)
    }

    pub(crate) fn postings(&self) -> Option<&Postings> {
        self.file.as_ref().map(|file| &file.postings)
    }

    /// The workbook's conditions with these invoices.
    pub(crate) fn apply(&self, book: &OutputBook, calculation: &Calculation) -> OutputBook {
        let rates: HashMap<&str, _> = calculation
            .conditions
            .iter()
            .filter_map(|condition| Some((condition.id.as_str(), condition.rate?)))
            .collect();
        book.with_invoiced(self.postings(), &self.links, |id| rates.get(id).copied())
    }

    /// Lets files written before count for the split conditions.
    pub(crate) fn follow(&self, files: &mut [Vec<Billed>]) {
        follow_links(files, &self.links);
    }

    /// Up to which day the amounts go; `Err` with a warning if that is not
    /// known.
    pub(crate) fn state(&self) -> Result<String, &'static str> {
        self.postings()
            .map(|postings| format!("SAP up to {}", text::day(postings.last_day)))
            .ok_or("⚠ Invoiced amounts are the workbook's and may be out of date")
    }

    /// What was invoiced under a number for a quarter, before any link.
    fn has_invoice(&self, book: &OutputBook, id: &str, quarter: Quarter) -> bool {
        if let Some(postings) = self.postings() {
            return postings
                .invoiced
                .iter()
                .any(|one| one.condition == id && one.quarter == quarter && !one.euros.is_zero());
        }
        let column = usize::from(quarter.number()) - 1;
        book.conditions.iter().any(|condition| {
            condition.id == id
                && condition
                    .invoiced
                    .get(column)
                    .is_some_and(|amount| !amount.is_zero())
        })
    }

    /// Why a link cannot be used with the workbook's conditions.
    pub(crate) fn problem(&self, book: &OutputBook, link: &SplitLink) -> Option<String> {
        let quarter = text::quarter(link.quarter);
        if link.note.is_empty() {
            Some("Write a note first.".to_owned())
        } else if link.from == link.to {
            Some("Type two different condition numbers.".to_owned())
        } else if !book.conditions.iter().any(|one| one.id == link.to) {
            Some(format!("The workbook has no condition \"{}\".", link.to))
        } else if !self.has_invoice(book, &link.from, link.quarter) {
            Some(format!(
                "Nothing is invoiced as \"{}\" for {quarter}.",
                link.from
            ))
        } else if self
            .links
            .iter()
            .any(|one| one.from == link.to && one.quarter == link.quarter)
        {
            let to = &link.to;
            Some(format!(
                "The invoices of {to} for {quarter} count for another condition."
            ))
        } else {
            None
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use soda_excel::{NewCell, NewSheet, new_workbook};

    use super::*;

    /// A file with an evaluation and postings of a text and euros, all on
    /// 30 September 2026.
    pub(crate) fn sap_file(postings: &[(&str, i64)]) -> Result<Vec<u8>> {
        let dated: Vec<_> = postings
            .iter()
            .map(|&(name, euros)| (name, euros, 46_295))
            .collect();
        dated_sap_file(&dated)
    }

    /// The same with the day of each posting as Excel counts it.
    pub(crate) fn dated_sap_file(postings: &[(&str, i64, u32)]) -> Result<Vec<u8>> {
        let head = [
            "Document Header Text",
            "Posting Date",
            "Amount in Doc. Curr.",
            "Document Currency",
            "Amount in Local Currency",
            "Local Currency",
            "G/L Account",
        ];
        let text = |text: &str| NewCell::Text(text.to_owned());
        let mut rows = vec![head.iter().map(|head| text(head)).collect::<Vec<_>>()];
        rows.extend(postings.iter().map(|&(name, euros, day)| {
            vec![
                text(name),
                NewCell::Number(day.into()),
                NewCell::Number(euros.into()),
                text("EUR"),
                NewCell::Number(euros.into()),
                text("EUR"),
                text("7"),
            ]
        }));
        let pivot = vec![vec![text("Row Labels")]];
        new_workbook(&[
            NewSheet {
                name: "PIVOT",
                rows: &pivot,
                head: 0,
            },
            NewSheet {
                name: "Sheet1",
                rows: &rows,
                head: 1,
            },
        ])
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::{test_support::sap_file, *};
    use crate::{
        book::test_support::TempDir, calculating::test_support::output_book,
        outputs::files::open_book,
    };

    #[test]
    fn test_read_postings_finds_their_sheet() -> Result<()> {
        let dir = TempDir::new("postings")?;
        let path = dir.file(
            "sap.xlsx",
            &sap_file(&[("W-1/26Q3", -5), ("Bonus Q3", -7)])?,
        )?;
        let file = read_postings(&path)?;
        assert_eq!(file.name, "sap.xlsx");
        assert_eq!(file.postings.invoiced.len(), 1);
        assert_eq!(file.postings.booked.len(), 1);
        let known = Invoices {
            file: Some(file),
            links: Vec::new(),
        };
        assert_eq!(known.state(), Ok("SAP up to 30 Sep 2026".to_owned()));
        assert!(Invoices::default().state().is_err());
        let other = dir.file("other.xlsx", &output_book(&[["W-1", "", "6", ""]])?)?;
        let error = read_postings(&other).err().context("it was accepted")?;
        assert!(format!("{error:#}").contains("other.xlsx"), "{error:#}");
        Ok(())
    }

    #[test]
    fn test_problem_names_what_is_wrong_with_a_link() -> Result<()> {
        let quarter = Quarter::new(2026, 3).context("Q3")?;
        let book = output_book(&[["W-1", "", "6", ""], ["W-2", "", "0", ""]])?;
        let opened = open_book(book, quarter)?;
        let dir = TempDir::new("links")?;
        let path = dir.file("sap.xlsx", &sap_file(&[("W-9/26Q3", -6)])?)?;
        let mut known = Invoices {
            file: Some(read_postings(&path)?),
            links: Vec::new(),
        };
        let link = |from: &str, to: &str, note: &str| SplitLink {
            from: from.to_owned(),
            quarter,
            to: to.to_owned(),
            note: note.to_owned(),
        };
        let good = link("W-9", "W-1", "split");
        for bad in [
            link("W-9", "W-1", ""),
            link("W-1", "W-1", "split"),
            link("W-9", "W-8", "split"),
            link("W-2", "W-1", "split"),
        ] {
            assert!(known.problem(&opened.book, &bad).is_some(), "{bad:?}");
        }
        assert_eq!(known.problem(&opened.book, &good), None);
        known.links.push(good.clone());
        let applied = known.apply(&opened.book, &opened.calculation);
        let first = applied.conditions.first().context("no condition")?;
        assert_eq!(first.invoiced.get(2), Some(&Decimal::from(6)));
        known.links = vec![link("W-1", "W-2", "split")];
        assert!(
            known.problem(&opened.book, &good).is_some(),
            "it would go on"
        );
        Ok(())
    }
}
