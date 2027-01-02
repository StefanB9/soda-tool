//! What the user decided for a closing, and the files written for it.

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, Row, params};
use rust_decimal::Decimal;
use soda_core::{
    Accounts, AccrualDecision, Adjustment, Counts, KeptLine, Month, OutputKind, Totals,
};

use crate::{Store, StoreError};

const READ: &str = "cannot read the closing";
const SAVE: &str = "cannot save the closing";
const PRICE_REDUCTION: &str = "accrual-account-price-reduction";
const SERVICE: &str = "accrual-account-service";

/// A file that was written for a closing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccrualFile {
    /// Its name.
    pub name: String,
    /// The month it is for.
    pub month: Month,
    /// The day it was written, counted from 1970-01-01.
    pub day: u32,
    /// What it accrues.
    pub lines: Vec<KeptLine>,
}

fn amount(text: String) -> Result<Decimal> {
    text.parse().map_err(|_| StoreError::BadAmount(text).into())
}

fn adjustment(row: &Row<'_>) -> Result<Adjustment> {
    let service: bool = row.get(2).context(READ)?;
    Ok(Adjustment {
        id: row.get(0).context(READ)?,
        company: row.get(1).context(READ)?,
        kind: if service {
            OutputKind::Service
        } else {
            OutputKind::PriceReduction
        },
        supplier: row.get(3).context(READ)?,
        amount: amount(row.get(4).context(READ)?)?,
        counts: Counts {
            ifrs: row.get(5).context(READ)?,
            hgb: row.get(6).context(READ)?,
        },
        reason: row.get(7).context(READ)?,
    })
}

impl Store {
    /// What the user decided about drafts and estimates in a month's closing.
    pub fn accrual_decisions(&self, month: Month) -> Result<BTreeMap<String, AccrualDecision>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT key, ifrs, hgb, note FROM accrual_decision WHERE year = ?1 AND month = ?2",
            )
            .context(READ)?;
        let read = |row: &Row<'_>| {
            let counts = Counts {
                ifrs: row.get(1)?,
                hgb: row.get(2)?,
            };
            let note = row.get(3)?;
            Ok((row.get(0)?, AccrualDecision { counts, note }))
        };
        statement
            .query_map([month.year(), month.number().into()], read)
            .context(READ)?
            .collect::<rusqlite::Result<_>>()
            .context(READ)
    }

    /// The latest note of each draft and estimate from earlier closings.
    pub fn earlier_accrual_notes(&self, month: Month) -> Result<BTreeMap<String, String>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT key, note FROM accrual_decision
                 WHERE (year, month) < (?1, ?2) AND note <> '' ORDER BY year, month",
            )
            .context(READ)?;
        // A later one replaces an earlier one.
        statement
            .query_map([month.year(), month.number().into()], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .context(READ)?
            .collect::<rusqlite::Result<_>>()
            .context(READ)
    }

    /// Remembers a decision for a month's closing.
    pub fn save_accrual_decision(
        &self,
        month: Month,
        key: &str,
        decision: &AccrualDecision,
    ) -> Result<()> {
        let counts = decision.counts;
        self.connection
            .execute(
                "INSERT OR REPLACE INTO accrual_decision (year, month, key, ifrs, hgb, note)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    month.year(),
                    month.number(),
                    key,
                    counts.ifrs,
                    counts.hgb,
                    decision.note
                ],
            )
            .context(SAVE)?;
        Ok(())
    }

    /// The last day whose postings count in a month's closing, if the user
    /// chose it.
    pub fn cut_off(&self, month: Month) -> Result<Option<u32>> {
        self.connection
            .query_row(
                "SELECT day FROM closing_cutoff WHERE year = ?1 AND month = ?2",
                [month.year(), month.number().into()],
                |row| row.get(0),
            )
            .optional()
            .context(READ)
    }

    /// Remembers that day for a month's closing; `None` forgets it.
    pub fn save_cut_off(&self, month: Month, day: Option<u32>) -> Result<()> {
        let (year, number) = (month.year(), month.number());
        let saved = if let Some(day) = day {
            self.connection.execute(
                "INSERT OR REPLACE INTO closing_cutoff VALUES (?1, ?2, ?3)",
                params![year, number, day],
            )
        } else {
            self.connection.execute(
                "DELETE FROM closing_cutoff WHERE year = ?1 AND month = ?2",
                params![year, number],
            )
        };
        saved.context(SAVE)?;
        Ok(())
    }

    /// The adjustments of a month's closing, the oldest first.
    pub fn adjustments(&self, month: Month) -> Result<Vec<Adjustment>> {
        self.read_adjustments("year = ?1 AND month = ?2", month)
    }

    /// The adjustments of the closing before that nobody has confirmed or
    /// dropped for this one.
    pub fn earlier_adjustments(&self, month: Month) -> Result<Vec<Adjustment>> {
        self.read_adjustments(
            "(year, month) = (SELECT year, month FROM accrual_adjustment
                              WHERE (year, month) < (?1, ?2)
                              ORDER BY year DESC, month DESC LIMIT 1)
             AND id NOT IN (SELECT earlier FROM accrual_adjustment
                            WHERE year = ?1 AND month = ?2 AND earlier IS NOT NULL)",
            month,
        )
    }

    fn read_adjustments(&self, which: &str, month: Month) -> Result<Vec<Adjustment>> {
        let mut statement = self
            .connection
            .prepare(&format!(
                "SELECT id, company, service, supplier, amount, ifrs, hgb, reason
                 FROM accrual_adjustment WHERE applies AND {which} ORDER BY id"
            ))
            .context(READ)?;
        let mut rows = statement
            .query([month.year(), month.number().into()])
            .context(READ)?;
        let mut found = Vec::new();
        while let Some(row) = rows.next().context(READ)? {
            found.push(adjustment(row)?);
        }
        Ok(found)
    }

    /// Adds an adjustment to a month's closing; its own number is not used.
    pub fn add_adjustment(&self, month: Month, adjustment: &Adjustment) -> Result<()> {
        self.insert_adjustment(month, adjustment, None, true)
    }

    /// Says whether an adjustment of an earlier closing still applies in a
    /// month's.
    pub fn answer_adjustment(
        &self,
        month: Month,
        earlier: &Adjustment,
        applies: bool,
    ) -> Result<()> {
        self.insert_adjustment(month, earlier, Some(earlier.id), applies)
    }

    fn insert_adjustment(
        &self,
        month: Month,
        adjustment: &Adjustment,
        earlier: Option<i64>,
        applies: bool,
    ) -> Result<()> {
        self.connection
            .execute(
                "INSERT INTO accrual_adjustment
                 (year, month, company, service, supplier, amount, ifrs, hgb, reason, applies,
                  earlier)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    month.year(),
                    month.number(),
                    adjustment.company,
                    adjustment.kind == OutputKind::Service,
                    adjustment.supplier,
                    adjustment.amount.to_string(),
                    adjustment.counts.ifrs,
                    adjustment.counts.hgb,
                    adjustment.reason,
                    applies,
                    earlier
                ],
            )
            .context(SAVE)?;
        Ok(())
    }

    /// Takes an adjustment away. One from an earlier closing is asked about
    /// again.
    pub fn remove_adjustment(&self, id: i64) -> Result<()> {
        self.connection
            .execute("DELETE FROM accrual_adjustment WHERE id = ?1", [id])
            .context(SAVE)?;
        Ok(())
    }

    /// The accounts of the accruals; empty until the user types them.
    pub fn accrual_accounts(&self) -> Result<Accounts> {
        Ok(Accounts {
            price_reduction: self.setting(PRICE_REDUCTION)?.unwrap_or_default(),
            service: self.setting(SERVICE)?.unwrap_or_default(),
        })
    }

    /// Remembers the accounts of the accruals.
    pub fn save_accrual_accounts(&self, accounts: &Accounts) -> Result<()> {
        self.save_setting(PRICE_REDUCTION, &accounts.price_reduction)?;
        self.save_setting(SERVICE, &accounts.service)
    }

    /// Remembers a file that was written for a closing.
    pub fn save_accrual_file(&mut self, file: &AccrualFile) -> Result<()> {
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        transaction
            .execute(
                "INSERT INTO accrual_file (name, year, month, written_on) VALUES (?1, ?2, ?3, ?4)",
                params![file.name, file.month.year(), file.month.number(), file.day],
            )
            .context(SAVE)?;
        let id = transaction.last_insert_rowid();
        for line in &file.lines {
            transaction
                .execute(
                    "INSERT INTO accrual_line (file, key, supplier, ifrs, hgb)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        id,
                        line.key,
                        line.supplier,
                        line.totals.ifrs.to_string(),
                        line.totals.hgb.to_string()
                    ],
                )
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// The last file that was written for a month's closing.
    pub fn last_accrual_file(&self, month: Month) -> Result<Option<AccrualFile>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT id, name, written_on FROM accrual_file
                 WHERE year = ?1 AND month = ?2 ORDER BY id DESC LIMIT 1",
            )
            .context(READ)?;
        let mut rows = statement
            .query([month.year(), month.number().into()])
            .context(READ)?;
        let Some(row) = rows.next().context(READ)? else {
            return Ok(None);
        };
        let id: i64 = row.get(0).context(READ)?;
        Ok(Some(AccrualFile {
            name: row.get(1).context(READ)?,
            month,
            day: row.get(2).context(READ)?,
            lines: self.accrual_lines(id)?,
        }))
    }

    fn accrual_lines(&self, file: i64) -> Result<Vec<KeptLine>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT key, supplier, ifrs, hgb FROM accrual_line WHERE file = ?1 ORDER BY key",
            )
            .context(READ)?;
        let mut rows = statement.query([file]).context(READ)?;
        let mut lines = Vec::new();
        while let Some(row) = rows.next().context(READ)? {
            lines.push(KeptLine {
                key: row.get(0).context(READ)?,
                supplier: row.get(1).context(READ)?,
                totals: Totals {
                    ifrs: amount(row.get(2).context(READ)?)?,
                    hgb: amount(row.get(3).context(READ)?)?,
                },
            });
        }
        Ok(lines)
    }
}
