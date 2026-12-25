//! Why amounts changed after they were invoiced.

use anyhow::{Context, Result};
use rusqlite::{Transaction, params};
use rust_decimal::Decimal;
use soda_core::{Billed, Quarter};

use crate::{Store, StoreError};

const READ: &str = "cannot read the corrections";
const SAVE: &str = "cannot remember the correction";

/// An amount that changed after it was invoiced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    /// The condition's number.
    pub condition: String,
    /// The supplier's name at the time.
    pub supplier: String,
    /// The currency of both amounts.
    pub currency: String,
    /// The quarter it is for.
    pub quarter: Quarter,
    /// What was invoiced.
    pub before: Decimal,
    /// What it should have been.
    pub after: Decimal,
    /// Why, in the user's words.
    pub reason: String,
    /// When the reason was given, in days from 1970-01-01.
    pub day: u32,
}

/// A remembered correction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedCorrection {
    /// The file that bills it; `None` as long as there is none.
    pub file: Option<i64>,
    /// The correction.
    pub correction: Correction,
}

/// An amount's only text, so that SQLite can compare it.
fn text(amount: Decimal) -> String {
    amount.normalize().to_string()
}

impl Store {
    /// Remembers corrections until a file bills them. One that is not in a
    /// file yet is replaced, unless it says that nothing is left.
    pub fn note_corrections(&mut self, corrections: &[Correction]) -> Result<()> {
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        for one in corrections {
            let (year, quarter) = (one.quarter.year(), one.quarter.number());
            let (before, after) = (text(one.before), text(one.after));
            transaction
                .execute(
                    "DELETE FROM correction
                     WHERE file IS NULL AND condition = ?1 AND year = ?2 AND quarter = ?3
                       AND (after_amount <> '0' OR before_amount = ?4)",
                    params![one.condition, year, quarter, before],
                )
                .and_then(|_| {
                    transaction.execute(
                        "INSERT INTO correction
                         (condition, supplier, currency, year, quarter, before_amount,
                          after_amount, reason, noted_on)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![
                            one.condition,
                            one.supplier,
                            one.currency,
                            year,
                            quarter,
                            before,
                            after,
                            one.reason,
                            one.day
                        ],
                    )
                })
                .context(SAVE)?;
        }
        transaction.commit().context(SAVE)
    }

    /// Every correction, by quarter and then the oldest first.
    pub fn corrections(&self) -> Result<Vec<SavedCorrection>> {
        let amount = |text: String| {
            text.parse()
                .map_err(|_| anyhow::Error::from(StoreError::BadAmount(text)))
        };
        let mut statement = self
            .connection
            .prepare(
                "SELECT file, condition, supplier, currency, year, quarter, before_amount,
                        after_amount, reason, noted_on
                 FROM correction ORDER BY year, quarter, id",
            )
            .context(READ)?;
        let mut rows = statement.query([]).context(READ)?;
        let mut corrections = Vec::new();
        while let Some(row) = rows.next().context(READ)? {
            corrections.push(SavedCorrection {
                file: row.get(0)?,
                correction: Correction {
                    condition: row.get(1)?,
                    supplier: row.get(2)?,
                    currency: row.get(3)?,
                    quarter: Quarter::new(row.get(4)?, row.get(5)?).context(READ)?,
                    before: amount(row.get(6)?)?,
                    after: amount(row.get(7)?)?,
                    reason: row.get(8)?,
                    day: row.get(9)?,
                },
            });
        }
        Ok(corrections)
    }
}

/// Ties the correction that a new line bills to the line's file.
pub(crate) fn bill(transaction: &Transaction<'_>, file: i64, line: &Billed) -> Result<()> {
    // Older files do not say what was invoiced before.
    let Some(before) = line.before else {
        return Ok(());
    };
    let after = if line.replaces {
        line.amount
    } else {
        before.invoiced + line.amount
    };
    transaction
        .execute(
            "UPDATE correction SET file = ?1
             WHERE file IS NULL AND condition = ?2 AND year = ?3 AND quarter = ?4
               AND before_amount = ?5 AND after_amount = ?6",
            params![
                file,
                line.condition,
                line.quarter.year(),
                line.quarter.number(),
                text(before.invoiced),
                text(after)
            ],
        )
        .context(SAVE)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::Context;
    use proptest::prelude::*;
    use soda_core::{Before, Billed, OutputKind};

    use super::*;
    use crate::NewOutput;

    fn correction(quarter: u8, before: i64, after: i64, reason: &str) -> Result<Correction> {
        Ok(Correction {
            condition: "W-1".to_owned(),
            supplier: "Acme".to_owned(),
            currency: "EUR".to_owned(),
            quarter: Quarter::new(2026, quarter).context("a valid quarter")?,
            before: Decimal::new(before, 2),
            after: Decimal::new(after, 2),
            reason: reason.to_owned(),
            day: 20_000,
        })
    }

    /// A file that bills one line for Q1.
    fn file(name: &str, amount: i64, replaces: bool, before: Option<i64>) -> Result<NewOutput> {
        let quarter = Quarter::new(2026, 1).context("a valid quarter")?;
        Ok(NewOutput {
            name: name.to_owned(),
            kind: OutputKind::Service,
            quarter,
            day: 20_001,
            lines: vec![Billed {
                condition: "W-1".to_owned(),
                quarter,
                amount: Decimal::new(amount, 2),
                replaces,
                before: before.map(|before| Before {
                    invoiced: Decimal::new(before, 2),
                    sap: Decimal::ZERO,
                }),
                shares: Vec::new(),
            }],
        })
    }

    fn files(store: &Store) -> Result<Vec<Option<i64>>> {
        Ok(store
            .corrections()?
            .into_iter()
            .map(|one| one.file)
            .collect())
    }

    #[test]
    fn test_note_corrections_replaces_the_reason_not_written_yet() -> Result<()> {
        let mut store = Store::in_memory()?;
        let other = correction(2, 500, 300, "typo")?;
        store.note_corrections(&[correction(1, 1000, 700, "typo")?, other.clone()])?;
        let new = correction(1, 1000, 600, "wrong base")?;
        store.note_corrections(std::slice::from_ref(&new))?;
        let saved: Vec<_> = store
            .corrections()?
            .into_iter()
            .map(|one| one.correction)
            .collect();
        assert_eq!(saved, [new, other]);
        Ok(())
    }

    #[test]
    fn test_save_outputs_ties_a_correction_to_its_file() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.note_corrections(&[correction(1, 1000, 700, "wrong base")?])?;
        store.save_outputs(&[file("old.xlsx", 700, true, None)?])?;
        store.save_outputs(&[file("other.xlsx", 600, true, Some(1000))?])?;
        assert_eq!(files(&store)?, [None], "an older file and another amount");
        store.save_outputs(&[file("new.xlsx", 700, true, Some(1000))?])?;
        let id = store.outputs()?.last().context("no file")?.id;
        assert_eq!(files(&store)?, [Some(id)]);
        // The next correction of the same amount is another one.
        store.note_corrections(&[correction(1, 700, 900, "late report")?])?;
        store.save_outputs(&[file("rise.xlsx", 200, false, Some(700))?])?;
        assert_eq!(files(&store)?, [Some(id), Some(id + 1)]);
        Ok(())
    }

    #[test]
    fn test_corrections_to_nothing_stay() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.note_corrections(&[correction(1, 1000, 0, "cancelled")?])?;
        store.note_corrections(&[correction(1, 1000, 0, "ended early")?])?;
        store.note_corrections(&[correction(1, 500, 700, "new terms")?])?;
        let reasons: Vec<_> = store
            .corrections()?
            .into_iter()
            .map(|one| one.correction.reason)
            .collect();
        assert_eq!(reasons, ["ended early", "new terms"]);
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_corrections_keep_every_amount(
            before in any::<i64>(),
            after in any::<i64>(),
            reason in "\\PC{1,20}",
        ) {
            let run = || {
                let mut store = Store::in_memory()?;
                let noted = correction(3, before, after, &reason)?;
                store.note_corrections(std::slice::from_ref(&noted))?;
                anyhow::Ok((noted, store.corrections()?))
            };
            let (noted, saved) = run().map_err(|error| TestCaseError::fail(error.to_string()))?;
            prop_assert_eq!(saved, [SavedCorrection { file: None, correction: noted }]);
        }
    }
}
