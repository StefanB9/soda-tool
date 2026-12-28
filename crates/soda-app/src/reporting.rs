//! The suppliers' reports and how far each one is.

use std::{collections::BTreeSet, fs, path::Path};

use anyhow::{Context, Result};
use soda_core::{
    CONDITIONS, Quarter, ReportPeriod, ReportStatus, ReportStep, Reporting, ReportingSupplier,
    Rhythm, read_reporting,
};
use soda_excel::Workbook;
use soda_store::{SavedReporting, Store};

use crate::{reports::ReportReview, sheet::sheet, text};

/// The sheet with the manual figures.
const FIGURES: &str = "Manual Entries";

/// Reads which suppliers report from a workbook.
pub(crate) fn open_reporting(path: &Path) -> Result<Reporting> {
    let read = || -> Result<_> {
        let workbook = Workbook::open(fs::read(path).context("cannot read the file")?)?;
        let (conditions, figures) = (sheet(&workbook, CONDITIONS)?, sheet(&workbook, FIGURES)?);
        Ok(read_reporting(&conditions, &figures)?)
    };
    read().with_context(|| format!("cannot use {}", path.display()))
}

/// The lists of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReportTab {
    /// Nobody asked for them.
    Missing,
    /// The user waits for them.
    Requested,
    /// They have to be entered.
    Arrived,
    /// Their figures are in the workbook.
    Entered,
    /// Their periods are not over.
    NotDue,
    /// Who reports.
    Senders,
}

impl ReportTab {
    /// All lists from left to right.
    pub(crate) const ALL: [Self; 6] = [
        Self::Missing,
        Self::Requested,
        Self::Arrived,
        Self::Entered,
        Self::NotDue,
        Self::Senders,
    ];
}

/// A supplier's report for one period.
#[derive(Debug, Clone)]
pub(crate) struct ReportLine<'a> {
    pub(crate) supplier: &'a str,
    pub(crate) period: ReportPeriod,
    pub(crate) status: ReportStatus,
    pub(crate) step: ReportStep,
    /// What the workbook says about the supplier.
    pub(crate) own: Option<&'a ReportingSupplier>,
    pub(crate) tab: ReportTab,
}

impl ReportLine<'_> {
    /// True if the workbook has all figures.
    pub(crate) fn in_workbook(&self) -> bool {
        self.own.is_some_and(|own| own.is_entered(self.period))
    }

    /// How many of the supplier's rows have figures.
    pub(crate) fn rows(&self) -> String {
        let own = self.own.filter(|own| !own.rows.is_empty());
        let entered = own.and_then(|own| Some((own.entered(self.period)?, own.rows.len())));
        entered.map_or_else(String::new, |(entered, all)| format!("{entered} of {all}"))
    }
}

/// A supplier that can report.
#[derive(Debug, Clone)]
pub(crate) struct Sender<'a> {
    pub(crate) name: &'a str,
    /// How often; `None` if it does not.
    pub(crate) rhythm: Option<Rhythm>,
    /// True before the user decided.
    pub(crate) is_new: bool,
    pub(crate) own: Option<&'a ReportingSupplier>,
}

/// All reports of a year.
#[derive(Debug, Clone)]
pub(crate) struct ReportingList {
    reporting: Reporting,
    saved: SavedReporting,
    /// Today, counted from 1970-01-01.
    day: u32,
}

impl ReportingList {
    pub(crate) fn new(reporting: Reporting, saved: SavedReporting, day: u32) -> Self {
        Self {
            reporting,
            saved,
            day,
        }
    }

    /// Takes over what the database has after a change.
    pub(crate) fn set_saved(&mut self, saved: SavedReporting) {
        self.saved = saved;
    }

    /// Every report of the workbook's year, the earliest periods first.
    pub(crate) fn lines(&self) -> Vec<ReportLine<'_>> {
        let senders = self.saved.senders.iter();
        let senders = senders.filter_map(|(name, rhythm)| Some((name, (*rhythm)?)));
        let mut lines: Vec<_> = senders
            .flat_map(|(name, rhythm)| {
                let periods = rhythm.periods(self.reporting.year).into_iter();
                periods.map(move |period| self.line(name, period))
            })
            .collect();
        lines.sort_by_key(|line| (line.period.months().1, line.supplier.to_lowercase()));
        lines
    }

    pub(crate) fn line<'a>(&'a self, supplier: &'a str, period: ReportPeriod) -> ReportLine<'a> {
        let key = (supplier.to_owned(), period);
        let status = self.saved.reports.get(&key).cloned().unwrap_or_default();
        let own = self.reporting.suppliers.get(supplier);
        let step = status.step(own.is_some_and(|own| own.is_entered(period)));
        let tab = match step {
            ReportStep::Missing if !period.is_over(self.day) => ReportTab::NotDue,
            ReportStep::Missing => ReportTab::Missing,
            ReportStep::Requested => ReportTab::Requested,
            ReportStep::Arrived => ReportTab::Arrived,
            ReportStep::Entered => ReportTab::Entered,
        };
        ReportLine {
            supplier,
            period,
            status,
            step,
            own,
            tab,
        }
    }

    /// Every supplier of the workbook with reports and those that the user
    /// added.
    pub(crate) fn senders(&self) -> Vec<Sender<'_>> {
        let names = self.reporting.suppliers.keys();
        let names: BTreeSet<&str> = names
            .chain(self.saved.senders.keys())
            .map(String::as_str)
            .collect();
        let senders = names.into_iter().map(|name| self.sender(name));
        let mut senders: Vec<_> = senders.collect();
        // Those that need the user come first.
        senders.sort_by_key(|sender| (!sender.is_new, sender.name.to_lowercase()));
        senders
    }

    pub(crate) fn sender<'a>(&'a self, name: &'a str) -> Sender<'a> {
        Sender {
            name,
            rhythm: self.saved.senders.get(name).copied().flatten(),
            is_new: !self.saved.senders.contains_key(name),
            own: self.reporting.suppliers.get(name),
        }
    }

    /// The suppliers about which the user has not decided.
    pub(crate) fn undecided(&self) -> Vec<&str> {
        let names = self.reporting.suppliers.keys().map(String::as_str);
        names
            .filter(|name| !self.saved.senders.contains_key(*name))
            .collect()
    }
}

/// A period, such as "Q3 2026", "Sep 2026" or "2026".
pub(crate) fn period_text(period: ReportPeriod) -> String {
    if let Ok(quarter) = Quarter::try_from(period) {
        return text::quarter(quarter);
    }
    let (first, last) = period.months();
    if first == last {
        format!("{} {}", text::months(&[first]), period.year())
    } else {
        period.year().to_string()
    }
}

/// Remembers that opened reports have arrived. Only those whose supplier the
/// user confirmed count.
pub(crate) fn note_arrivals(review: &ReportReview, store: &mut Store, day: u32) -> Result<()> {
    let saved = store.reporting()?;
    let mut arrived = Vec::new();
    for file in review.files() {
        let Some(id) = review.choices().suppliers.get(&file.report.key()) else {
            continue;
        };
        let mut rows = review.sheets().rows.iter();
        let Some(row) = rows.find(|row| row.key.supplier_id == *id && !id.is_empty()) else {
            continue;
        };
        let supplier = &row.supplier;
        let Some(Some(rhythm)) = saved.senders.get(supplier) else {
            continue;
        };
        for period in file.report.periods(*rhythm) {
            let known = saved.reports.get(&(supplier.clone(), period));
            let mut status = known.cloned().unwrap_or_default();
            if status.arrived.is_none() {
                status.arrived = Some(day);
                arrived.push((supplier.as_str(), period, status));
            }
        }
    }
    let arrived = arrived.iter();
    store.save_reports(arrived.map(|(supplier, period, status)| (*supplier, *period, status)))
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};
    use soda_core::ReportingRow;

    use super::*;

    /// 2026-09-04.
    const DAY: u32 = 20_700;

    fn list(senders: &[(&str, Option<Rhythm>)]) -> Result<(Store, ReportingList)> {
        let mut store = Store::in_memory()?;
        store.save_report_senders(senders.iter().copied())?;
        let acme = ReportingSupplier {
            conditions: 2,
            rows: vec![
                ReportingRow {
                    row: 7,
                    name: "Total".to_owned(),
                    entered: [true, false, false, false],
                },
                ReportingRow {
                    row: 8,
                    name: "Dry".to_owned(),
                    entered: [true, true, false, false],
                },
            ],
        };
        let reporting = Reporting {
            year: 2026,
            suppliers: [
                ("Acme".to_owned(), acme),
                ("Bolt".to_owned(), ReportingSupplier::default()),
            ]
            .into(),
        };
        let list = ReportingList::new(reporting, store.reporting()?, DAY);
        Ok((store, list))
    }

    #[test]
    fn test_lines_follow_the_workbook_and_the_calendar() -> Result<()> {
        let (_, own) = list(&[("Acme", Some(Rhythm::Quarterly)), ("Bolt", None)])?;
        let lines: Vec<_> = own
            .lines()
            .iter()
            .map(|line| (period_text(line.period), line.tab, line.rows()))
            .collect();
        let expected = [
            ("Q1 2026", ReportTab::Entered, "2 of 2"),
            ("Q2 2026", ReportTab::Missing, "1 of 2"),
            ("Q3 2026", ReportTab::NotDue, "0 of 2"),
            ("Q4 2026", ReportTab::NotDue, "0 of 2"),
        ];
        assert_eq!(
            lines,
            expected.map(|(period, tab, rows)| (period.to_owned(), tab, rows.to_owned()))
        );
        let (_, own) = list(&[
            ("Acme", Some(Rhythm::Monthly)),
            ("Cork", Some(Rhythm::Yearly)),
        ])?;
        let lines = own.lines();
        assert_eq!(lines.len(), 13);
        let first = lines.first().context("no line")?;
        assert_eq!(
            (period_text(first.period), first.tab),
            ("Jan 2026".to_owned(), ReportTab::Missing)
        );
        assert_eq!(first.rows(), "");
        let year = lines.last().context("no line")?;
        assert_eq!(
            (year.supplier, period_text(year.period)),
            ("Cork", "2026".to_owned())
        );
        Ok(())
    }

    #[test]
    fn test_undecided_suppliers_come_first() -> Result<()> {
        let (mut store, mut own) = list(&[("Aldo", Some(Rhythm::Yearly)), ("Acme", None)])?;
        let names = |list: &ReportingList| -> Vec<String> {
            list.senders()
                .iter()
                .map(|own| own.name.to_owned())
                .collect()
        };
        assert_eq!(names(&own), ["Bolt", "Acme", "Aldo"]);
        assert_eq!(own.undecided(), ["Bolt"]);
        assert!(!own.sender("Acme").is_new);
        store.save_report_senders([("Bolt", Some(Rhythm::Quarterly))])?;
        own.set_saved(store.reporting()?);
        assert_eq!(own.undecided(), [""; 0]);
        Ok(())
    }
}
