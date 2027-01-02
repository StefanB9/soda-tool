//! What SAP has posted, and which invoices count for another condition.

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, Row, params};
use rust_decimal::Decimal;
use soda_core::{Month, Postings, Quarter, SapAccrual, SapInvoiced, SapLoose, SplitLink};

use crate::{Store, StoreError};

const READ: &str = "cannot read the SAP postings";
const SAVE: &str = "cannot save the SAP postings";
const LINKS: &str = "cannot read the split conditions";

/// The postings and the file they come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SapFile {
    /// Its name.
    pub name: String,
    /// What it holds, added up.
    pub postings: Postings,
}

fn amount(text: String) -> Result<Decimal> {
    text.parse().map_err(|_| StoreError::BadAmount(text).into())
}

fn quarter(year: u16, number: u8) -> Result<Quarter> {
    Quarter::new(year, number).context("the database has an unknown quarter")
}

impl Store {
    /// The postings that were loaded last.
    pub fn sap(&self) -> Result<Option<SapFile>> {
        let file = self
            .connection
            .query_row(
                "SELECT name, last_day FROM sap_file WHERE last_day > 0",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .context(READ)?;
        let Some((name, last_day)) = file else {
            return Ok(None);
        };
        let invoiced = self.sap_rows(
            "SELECT condition, year, quarter, currency, amount, euros, posted_on FROM sap_invoiced",
            |row| {
                Ok(SapInvoiced {
                    condition: row.get(0)?,
                    quarter: quarter(row.get(1)?, row.get(2)?)?,
                    currency: row.get(3)?,
                    amount: amount(row.get(4)?)?,
                    euros: amount(row.get(5)?)?,
                    day: row.get(6)?,
                })
            },
        )?;
        let booked = self.sap_rows(
            "SELECT year, quarter, posted_year, posted_month, account, euros FROM sap_accrual",
            |row| {
                Ok(SapAccrual {
                    quarter: quarter(row.get(0)?, row.get(1)?)?,
                    month: Month::new(row.get(2)?, row.get(3)?)
                        .context("the database has an unknown month")?,
                    account: row.get(4)?,
                    euros: amount(row.get(5)?)?,
                })
            },
        )?;
        let loose = self.sap_rows("SELECT text, account, count, euros FROM sap_loose", |row| {
            Ok(SapLoose {
                text: row.get(0)?,
                account: row.get(1)?,
                count: row.get(2)?,
                euros: amount(row.get(3)?)?,
            })
        })?;
        let numbers = self.sap_rows("SELECT number FROM sap_number", |row| Ok(row.get(0)?))?;
        Ok(Some(SapFile {
            name,
            postings: Postings {
                last_day,
                invoiced,
                booked,
                loose,
                numbers: numbers.into_iter().collect(),
            },
        }))
    }

    /// True if the file has to be loaded again, because an older version of
    /// the app kept too little of it.
    pub fn is_sap_outdated(&self) -> Result<bool> {
        self.connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sap_file WHERE last_day = 0)",
                [],
                |row| row.get(0),
            )
            .context(READ)
    }

    fn sap_rows<T>(&self, query: &str, read: impl Fn(&Row<'_>) -> Result<T>) -> Result<Vec<T>> {
        let mut statement = self.connection.prepare(query).context(READ)?;
        statement
            .query_and_then([], read)
            .context(READ)?
            .collect::<Result<_>>()
            .context(READ)
    }

    /// Keeps the postings of a file in place of those before.
    pub fn save_sap(&mut self, file: &SapFile) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        for table in [
            "sap_file",
            "sap_invoiced",
            "sap_accrual",
            "sap_loose",
            "sap_number",
        ] {
            transaction
                .execute(&format!("DELETE FROM {table}"), [])
                .context(SAVE)?;
        }
        let postings = &file.postings;
        transaction
            .execute(
                "INSERT INTO sap_file VALUES (1, ?1, ?2)",
                params![file.name, postings.last_day],
            )
            .context(SAVE)?;
        {
            let mut insert = transaction
                .prepare("INSERT INTO sap_invoiced VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")
                .context(SAVE)?;
            for one in &postings.invoiced {
                insert
                    .execute(params![
                        one.condition,
                        one.quarter.year(),
                        one.quarter.number(),
                        one.currency,
                        one.day,
                        one.amount.to_string(),
                        one.euros.to_string(),
                    ])
                    .context(SAVE)?;
            }
            let mut insert = transaction
                .prepare("INSERT INTO sap_accrual VALUES (?1, ?2, ?3, ?4, ?5, ?6)")
                .context(SAVE)?;
            for one in &postings.booked {
                insert
                    .execute(params![
                        one.quarter.year(),
                        one.quarter.number(),
                        one.month.year(),
                        one.month.number(),
                        one.account,
                        one.euros.to_string(),
                    ])
                    .context(SAVE)?;
            }
            let mut insert = transaction
                .prepare("INSERT INTO sap_number VALUES (?1)")
                .context(SAVE)?;
            for number in &postings.numbers {
                insert.execute([number]).context(SAVE)?;
            }
            let mut insert = transaction
                .prepare("INSERT INTO sap_loose VALUES (?1, ?2, ?3, ?4)")
                .context(SAVE)?;
            for one in &postings.loose {
                insert
                    .execute(params![
                        one.text,
                        one.account,
                        one.count,
                        one.euros.to_string()
                    ])
                    .context(SAVE)?;
            }
        }
        transaction.commit().context(SAVE)
    }

    /// The conditions whose invoices count for another one.
    pub fn split_links(&self) -> Result<Vec<SplitLink>> {
        let mut statement = self
            .connection
            .prepare("SELECT invoiced_as, year, quarter, counts_for, note FROM split_link")
            .context(LINKS)?;
        statement
            .query_and_then([], |row| {
                Ok(SplitLink {
                    from: row.get(0)?,
                    quarter: quarter(row.get(1)?, row.get(2)?)?,
                    to: row.get(3)?,
                    note: row.get(4)?,
                })
            })
            .context(LINKS)?
            .collect::<Result<_>>()
            .context(LINKS)
    }

    /// Lets the invoices of a condition count for another one, instead of an
    /// earlier link of the same invoices.
    pub fn save_split_link(&self, link: &SplitLink) -> Result<()> {
        self.connection
            .execute(
                "INSERT OR REPLACE INTO split_link VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    link.from,
                    link.quarter.year(),
                    link.quarter.number(),
                    link.to,
                    link.note,
                ],
            )
            .context("cannot save the split condition")?;
        Ok(())
    }

    /// Lets the invoices of a condition count for itself again.
    pub fn remove_split_link(&self, from: &str, quarter: Quarter) -> Result<()> {
        self.connection
            .execute(
                "DELETE FROM split_link WHERE invoiced_as = ?1 AND year = ?2 AND quarter = ?3",
                params![from, quarter.year(), quarter.number()],
            )
            .context("cannot remove the split condition")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, condition: &str) -> Result<SapFile> {
        let quarter = quarter(2026, 3)?;
        Ok(SapFile {
            name: name.to_owned(),
            postings: Postings {
                last_day: 20_000,
                invoiced: vec![SapInvoiced {
                    condition: condition.to_owned(),
                    quarter,
                    day: 19_999,
                    currency: "GBP".to_owned(),
                    amount: Decimal::new(1050, 2),
                    euros: Decimal::new(-1200, 2),
                }],
                booked: vec![SapAccrual {
                    quarter,
                    month: Month::new(2026, 10).context("October")?,
                    account: "7".to_owned(),
                    euros: Decimal::ONE,
                }],
                loose: vec![SapLoose {
                    text: String::new(),
                    account: "8".to_owned(),
                    count: 3,
                    euros: Decimal::TEN,
                }],
                numbers: [condition.to_owned()].into(),
            },
        })
    }

    #[test]
    fn test_save_sap_replaces_the_earlier_file() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert_eq!(store.sap()?, None);
        store.save_sap(&file("a.xlsx", "W-1")?)?;
        let second = file("b.xlsx", "W-2")?;
        store.save_sap(&second)?;
        assert_eq!(store.sap()?, Some(second));
        assert!(!store.is_sap_outdated()?);
        Ok(())
    }

    #[test]
    fn test_split_links_are_kept_until_removed() -> Result<()> {
        let store = Store::in_memory()?;
        let third = quarter(2026, 3)?;
        let link = |to: &str| SplitLink {
            from: "W-1".to_owned(),
            quarter: third,
            to: to.to_owned(),
            note: "split".to_owned(),
        };
        store.save_split_link(&link("W-2"))?;
        store.save_split_link(&link("W-3"))?;
        assert_eq!(store.split_links()?, [link("W-3")]);
        store.remove_split_link("W-1", quarter(2026, 2)?)?;
        assert_eq!(store.split_links()?.len(), 1, "it is another quarter");
        store.remove_split_link("W-1", third)?;
        assert_eq!(store.split_links()?, []);
        Ok(())
    }
}
