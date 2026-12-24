//! The key figures of the workbook copies that were checked.

use anyhow::{Context, Result};
use rusqlite::{Row, params};
use rust_decimal::Decimal;
use soda_core::{ConditionFigures, FigureName, Quarter, Snapshot};

use crate::{Store, StoreError};

/// A workbook copy that was checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedCopy {
    /// Its number; later copies have larger ones.
    pub id: i64,
    /// The file's name.
    pub file_name: String,
    /// When it was checked, in days from 1970-01-01.
    pub day: u32,
    /// The quarter it was set to.
    pub quarter: Option<Quarter>,
}

const READ: &str = "cannot read the checked copies";
const SAVE: &str = "cannot remember the checked copy";

impl Store {
    /// Every checked copy, the latest first.
    pub fn copies(&self) -> Result<Vec<CheckedCopy>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT id, file_name, checked_on, year, quarter FROM checked_copy
                 ORDER BY id DESC",
            )
            .context(READ)?;
        statement
            .query_map([], |row| {
                let quarter = row.get::<_, Option<u16>>(3)?.zip(row.get(4)?);
                Ok(CheckedCopy {
                    id: row.get(0)?,
                    file_name: row.get(1)?,
                    day: row.get(2)?,
                    quarter: quarter.and_then(|(year, number)| Quarter::new(year, number)),
                })
            })
            .and_then(Iterator::collect)
            .context(READ)
    }

    /// The key figures of a copy.
    pub fn snapshot(&self, copy: &CheckedCopy) -> Result<Snapshot> {
        let mut snapshot = Snapshot {
            quarter: copy.quarter,
            ..Snapshot::default()
        };
        let mut statement = self
            .connection
            .prepare(
                "SELECT condition, supplier, description, status, percent, base, value
                 FROM copy_condition WHERE copy = ?1",
            )
            .context(READ)?;
        let mut rows = statement.query([copy.id]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let figures = ConditionFigures {
                supplier: row.get(1)?,
                description: row.get(2)?,
                status: row.get(3)?,
                percent: number(row, 4)?,
                base: number(row, 5)?,
                value: number(row, 6)?,
            };
            snapshot.conditions.insert(row.get(0)?, figures);
        }
        let mut statement = self
            .connection
            .prepare(
                "SELECT supplier, description, q1, q2, q3, q4 FROM copy_figure WHERE copy = ?1",
            )
            .context(READ)?;
        let mut rows = statement.query([copy.id]).context(READ)?;
        while let Some(row) = rows.next().context(READ)? {
            let name = FigureName {
                supplier: row.get(0)?,
                description: row.get(1)?,
            };
            let quarters = [
                number(row, 2)?,
                number(row, 3)?,
                number(row, 4)?,
                number(row, 5)?,
            ];
            snapshot.figures.insert(name, quarters);
        }
        Ok(snapshot)
    }

    /// Remembers a copy and returns its number. One with the same figures is
    /// remembered only once.
    pub fn save_copy(&mut self, file_name: &str, day: u32, snapshot: &Snapshot) -> Result<i64> {
        for copy in self.copies()? {
            if copy.quarter == snapshot.quarter && self.snapshot(&copy)? == *snapshot {
                return Ok(copy.id);
            }
        }
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        transaction
            .execute(
                "INSERT INTO checked_copy (file_name, checked_on, year, quarter)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    file_name,
                    day,
                    snapshot.quarter.map(Quarter::year),
                    snapshot.quarter.map(Quarter::number)
                ],
            )
            .context(SAVE)?;
        let id = transaction.last_insert_rowid();
        {
            let mut insert = transaction
                .prepare("INSERT INTO copy_condition VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")
                .context(SAVE)?;
            for (condition, figures) in &snapshot.conditions {
                insert
                    .execute(params![
                        id,
                        condition,
                        figures.supplier,
                        figures.description,
                        figures.status,
                        text(figures.percent),
                        text(figures.base),
                        text(figures.value)
                    ])
                    .context(SAVE)?;
            }
            let mut insert = transaction
                .prepare("INSERT INTO copy_figure VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")
                .context(SAVE)?;
            for (name, quarters) in &snapshot.figures {
                let [q1, q2, q3, q4] = quarters.map(text);
                insert
                    .execute(params![id, name.supplier, name.description, q1, q2, q3, q4])
                    .context(SAVE)?;
            }
        }
        transaction.commit().context(SAVE)?;
        Ok(id)
    }
}

fn text(number: Option<Decimal>) -> Option<String> {
    number.map(|number| number.to_string())
}

fn number(row: &Row<'_>, column: usize) -> Result<Option<Decimal>> {
    let text: Option<String> = row.get(column).context(READ)?;
    let number = text.map(|text| text.parse().map_err(|_| StoreError::BadFigure(text)));
    Ok(number.transpose()?)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn snapshot(base: i64) -> Snapshot {
        let figures = ConditionFigures {
            supplier: "Acme".to_owned(),
            description: "Bonus".to_owned(),
            status: "certain".to_owned(),
            percent: Some(Decimal::new(2, 2)),
            base: Some(base.into()),
            value: None,
        };
        Snapshot {
            quarter: Quarter::new(2026, 3),
            conditions: [("W-1".to_owned(), figures)].into(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn test_save_copy_keeps_the_same_figures_once() -> Result<()> {
        let mut store = Store::in_memory()?;
        let first = store.save_copy("a.xlsm", 1, &snapshot(1))?;
        let second = store.save_copy("b.xlsm", 2, &snapshot(2))?;
        assert!(second > first);
        assert_eq!(store.save_copy("again.xlsm", 3, &snapshot(1))?, first);
        let copies = store.copies()?;
        let names: Vec<_> = copies
            .iter()
            .map(|copy| (copy.id, copy.file_name.as_str(), copy.day, copy.quarter))
            .collect();
        let quarter = Quarter::new(2026, 3);
        assert_eq!(
            names,
            [
                (second, "b.xlsm", 2, quarter),
                (first, "a.xlsm", 1, quarter)
            ]
        );
        Ok(())
    }

    #[test]
    fn test_snapshot_names_an_unreadable_figure() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.save_copy("a.xlsm", 1, &snapshot(1))?;
        store
            .connection
            .execute("UPDATE copy_condition SET base = 'much'", [])?;
        let copy = store.copies()?.pop().context("no copy")?;
        let error = store.snapshot(&copy).err().context("it was read")?;
        assert_eq!(
            error.downcast_ref(),
            Some(&StoreError::BadFigure("much".to_owned()))
        );
        Ok(())
    }

    fn number() -> impl Strategy<Value = Option<Decimal>> {
        proptest::option::of(
            (any::<i64>(), 0_u32..9).prop_map(|(digits, scale)| Decimal::new(digits, scale)),
        )
    }

    prop_compose! {
        fn any_snapshot()(
            quarter in proptest::option::of(1_u8..=4),
            conditions in proptest::collection::btree_map(
                ".{0,6}",
                (".{0,6}", ".{0,6}", ".{0,6}", number(), number(), number()),
                0..4,
            ),
            figures in proptest::collection::btree_map(
                (".{0,6}", ".{0,6}"),
                [number(), number(), number(), number()],
                0..4,
            ),
        ) -> Snapshot {
            Snapshot {
                quarter: quarter.and_then(|quarter| Quarter::new(2026, quarter)),
                conditions: conditions
                    .into_iter()
                    .map(|(id, (supplier, description, status, percent, base, value))| {
                        let figures = ConditionFigures {
                            supplier,
                            description,
                            status,
                            percent,
                            base,
                            value,
                        };
                        (id, figures)
                    })
                    .collect(),
                figures: figures
                    .into_iter()
                    .map(|((supplier, description), figures)| {
                        (FigureName { supplier, description }, figures)
                    })
                    .collect(),
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_snapshot_returns_what_was_saved(saved in any_snapshot()) {
            let read = (|| {
                let mut store = Store::in_memory()?;
                store.save_copy("a.xlsm", 1, &saved)?;
                let copy = store.copies()?.pop().context("no copy")?;
                store.snapshot(&copy)
            })();
            match read {
                Ok(read) => prop_assert_eq!(read, saved),
                Err(error) => prop_assert!(false, "{error:#}"),
            }
        }
    }
}
