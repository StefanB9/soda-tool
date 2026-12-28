//! Which suppliers send reports, and how far each report is.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use rusqlite::params;
use soda_core::{ReportPeriod, ReportStatus, Rhythm};

use crate::Store;

const READ: &str = "cannot read the state of the reports";
const SAVE: &str = "cannot remember the state of the report";

/// What the user decided about suppliers' reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedReporting {
    /// How often each supplier reports; `None` for those that do not.
    pub senders: BTreeMap<String, Option<Rhythm>>,
    /// The reports by supplier and period.
    pub reports: BTreeMap<(String, ReportPeriod), ReportStatus>,
}

impl Store {
    /// What the user decided about suppliers' reports.
    pub fn reporting(&self) -> Result<SavedReporting> {
        let senders = self
            .connection
            .prepare("SELECT supplier, rhythm FROM report_sender")
            .context(READ)?
            .query_and_then([], |row| {
                let rhythm: Option<String> = row.get(1)?;
                let rhythm = rhythm
                    .map(|code| Rhythm::from_code(&code).context("an unknown rhythm"))
                    .transpose()?;
                anyhow::Ok((row.get(0)?, rhythm))
            })
            .context(READ)?
            .collect::<Result<_>>()
            .context(READ)?;
        let reports = self
            .connection
            .prepare(
                "SELECT supplier, year, first, last, requested, arrived, entered, is_open, note
                 FROM report_status",
            )
            .context(READ)?
            .query_and_then([], |row| {
                let period = ReportPeriod::new(row.get(1)?, row.get(2)?, row.get(3)?);
                let status = ReportStatus {
                    requested: row.get(4)?,
                    arrived: row.get(5)?,
                    entered: row.get(6)?,
                    is_open: row.get(7)?,
                    note: row.get(8)?,
                };
                let key = (row.get(0)?, period.context("an unknown period")?);
                anyhow::Ok((key, status))
            })
            .context(READ)?
            .collect::<Result<_>>()
            .context(READ)?;
        Ok(SavedReporting { senders, reports })
    }

    /// Remembers how often suppliers report; `None` for those that do not.
    pub fn save_report_senders<'a>(
        &mut self,
        senders: impl IntoIterator<Item = (&'a str, Option<Rhythm>)>,
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for (supplier, rhythm) in senders {
            transaction
                .execute(
                    "INSERT OR REPLACE INTO report_sender VALUES (?1, ?2)",
                    params![supplier, rhythm.map(Rhythm::code)],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Remembers how far reports are.
    pub fn save_reports<'a>(
        &mut self,
        reports: impl IntoIterator<Item = (&'a str, ReportPeriod, &'a ReportStatus)>,
    ) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for (supplier, period, status) in reports {
            let (first, last) = period.months();
            transaction
                .execute(
                    "INSERT OR REPLACE INTO report_status
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        supplier,
                        period.year(),
                        first,
                        last,
                        status.requested,
                        status.arrived,
                        status.entered,
                        status.is_open,
                        status.note
                    ],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reports_are_kept_by_supplier_and_period() -> Result<()> {
        let mut store = Store::in_memory()?;
        let rhythms = [("Acme", Some(Rhythm::Quarterly)), ("Bolt", None)];
        store.save_report_senders(rhythms)?;
        store.save_report_senders([("Acme", Some(Rhythm::Monthly))])?;
        let period = ReportPeriod::new(2026, 7, 9).context("no quarter")?;
        let other = ReportPeriod::new(2026, 9, 9).context("no month")?;
        let status = ReportStatus {
            requested: Some(5),
            arrived: None,
            entered: Some(7),
            is_open: true,
            note: "reminded".to_owned(),
        };
        let empty = ReportStatus::default();
        store.save_reports([("Acme", period, &empty), ("Acme", other, &empty)])?;
        store.save_reports([("Acme", period, &status)])?;
        let saved = store.reporting()?;
        let expected = [
            ("Acme".to_owned(), Some(Rhythm::Monthly)),
            ("Bolt".to_owned(), None),
        ];
        assert_eq!(saved.senders, BTreeMap::from(expected));
        let get = |period| saved.reports.get(&("Acme".to_owned(), period));
        assert_eq!((get(period), get(other)), (Some(&status), Some(&empty)));
        Ok(())
    }
}
