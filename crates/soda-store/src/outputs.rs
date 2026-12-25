//! What went into the files for accounting.

use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, Transaction, params};
use rust_decimal::Decimal;
use soda_core::{Before, Billed, Layout, OutputKind, Quarter, Reasons, ServiceCodes, Share};

use crate::{Store, StoreError, corrections::bill};

const READ: &str = "cannot read the files for accounting";
const SAVE: &str = "cannot remember the files for accounting";

/// The settings with the codes of the service file.
const CODES: [&str; 3] = [
    "service-reason-percent",
    "service-reason-fixed",
    "service-language",
];

/// A file to remember.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewOutput {
    /// Its name without the folder.
    pub name: String,
    /// Which file it is.
    pub kind: OutputKind,
    /// The quarter it was written for.
    pub quarter: Quarter,
    /// When it was saved here, in days from 1970-01-01.
    pub day: u32,
    /// What it bills.
    pub lines: Vec<Billed>,
}

/// A remembered file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// Its number in the database.
    pub id: i64,
    /// False if it never went to accounting.
    pub used: bool,
    /// The file.
    pub file: NewOutput,
}

fn word(kind: OutputKind) -> &'static str {
    match kind {
        OutputKind::PriceReduction => "price",
        OutputKind::Service => "service",
    }
}

fn kind(word: &str) -> OutputKind {
    if word == "service" {
        OutputKind::Service
    } else {
        OutputKind::PriceReduction
    }
}

fn amount(text: &str) -> Result<Decimal> {
    let bad = |_| StoreError::BadAmount(text.to_owned());
    Ok(text.parse().map_err(bad)?)
}

fn quarter(year: u16, number: u8) -> Result<Quarter> {
    Quarter::new(year, number).context(READ)
}

impl Store {
    /// Every remembered file, the oldest first.
    pub fn outputs(&self) -> Result<Vec<Output>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT id, name, kind, year, quarter, saved_on, used FROM output_file
                 ORDER BY year, quarter, id",
            )
            .context(READ)?;
        let mut rows = statement.query([]).context(READ)?;
        let mut outputs = Vec::new();
        while let Some(row) = rows.next().context(READ)? {
            let id = row.get(0)?;
            let word: String = row.get(2)?;
            outputs.push(Output {
                id,
                used: row.get(6)?,
                file: NewOutput {
                    name: row.get(1)?,
                    kind: kind(&word),
                    quarter: quarter(row.get(3)?, row.get(4)?)?,
                    day: row.get(5)?,
                    lines: self.lines(id)?,
                },
            });
        }
        Ok(outputs)
    }

    fn lines(&self, file: i64) -> Result<Vec<Billed>> {
        let mut shares = self
            .connection
            .prepare("SELECT account, share FROM output_share WHERE line = ?1 ORDER BY position")
            .context(READ)?;
        let mut statement = self
            .connection
            .prepare(
                "SELECT id, condition, year, quarter, amount, replaces, invoiced_before, \
                 sap_before
                 FROM output_line WHERE file = ?1 ORDER BY id",
            )
            .context(READ)?;
        let mut rows = statement.query([file]).context(READ)?;
        let mut lines = Vec::new();
        while let Some(row) = rows.next().context(READ)? {
            let id: i64 = row.get(0)?;
            let sum: String = row.get(4)?;
            let before: (Option<String>, Option<String>) = (row.get(6)?, row.get(7)?);
            let before = match before {
                (Some(invoiced), Some(sap)) => Some(Before {
                    invoiced: amount(&invoiced)?,
                    sap: amount(&sap)?,
                }),
                _ => None,
            };
            let shares = shares
                .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))
                .and_then(Iterator::collect::<rusqlite::Result<Vec<(String, String)>>>)
                .context(READ)?;
            lines.push(Billed {
                condition: row.get(1)?,
                quarter: quarter(row.get(2)?, row.get(3)?)?,
                amount: amount(&sum)?,
                replaces: row.get(5)?,
                before,
                shares: shares
                    .into_iter()
                    .map(|(account, share): (String, String)| {
                        Ok(Share {
                            account,
                            share: amount(&share)?,
                        })
                    })
                    .collect::<Result<_>>()?,
            });
        }
        Ok(lines)
    }

    /// Remembers files; all of them or none.
    pub fn save_outputs(&mut self, files: &[NewOutput]) -> Result<()> {
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        for file in files {
            insert(&transaction, file).with_context(|| format!("{SAVE}: \"{}\"", file.name))?;
        }
        transaction.commit().context(SAVE)
    }

    /// Says whether a file went to accounting.
    pub fn use_output(&self, id: i64, used: bool) -> Result<()> {
        self.connection
            .execute(
                "UPDATE output_file SET used = ?2 WHERE id = ?1",
                params![id, used],
            )
            .context(SAVE)?;
        Ok(())
    }

    /// The known layouts, the price reduction file first.
    pub fn layouts(&self) -> Result<Vec<Layout>> {
        let mut layouts = Vec::new();
        for kind in [OutputKind::PriceReduction, OutputKind::Service] {
            let sheet: Option<String> = self
                .connection
                .query_row(
                    "SELECT sheet FROM output_layout WHERE kind = ?1",
                    [word(kind)],
                    |row| row.get(0),
                )
                .optional()
                .context(READ)?;
            let Some(sheet) = sheet else {
                continue;
            };
            let mut statement = self
                .connection
                .prepare(
                    "SELECT row, header FROM output_header WHERE kind = ?1 ORDER BY row, position",
                )
                .context(READ)?;
            let mut rows = statement.query([word(kind)]).context(READ)?;
            let mut head: Vec<Vec<String>> = Vec::new();
            let mut last_row = None;
            while let Some(row) = rows.next().context(READ)? {
                let number: i64 = row.get(0)?;
                if last_row != Some(number) {
                    last_row = Some(number);
                    head.push(Vec::new());
                }
                if let Some(last) = head.last_mut() {
                    last.push(row.get(1)?);
                }
            }
            layouts.push(Layout { kind, sheet, head });
        }
        Ok(layouts)
    }

    /// Remembers a layout in place of the one before.
    pub fn save_layout(&mut self, layout: &Layout) -> Result<()> {
        const CONTEXT: &str = "cannot remember how the file is laid out";
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        let kind = word(layout.kind);
        // Its headers go with it.
        transaction
            .execute("DELETE FROM output_layout WHERE kind = ?1", [kind])
            .and_then(|_| {
                transaction.execute(
                    "INSERT INTO output_layout VALUES (?1, ?2)",
                    [kind, &layout.sheet],
                )
            })
            .context(CONTEXT)?;
        for (row, headers) in (0_i64..).zip(&layout.head) {
            for (position, header) in (0_i64..).zip(headers) {
                transaction
                    .execute(
                        "INSERT INTO output_header VALUES (?1, ?2, ?3, ?4)",
                        params![kind, row, position, header],
                    )
                    .context(CONTEXT)?;
            }
        }
        transaction.commit().context(CONTEXT)
    }

    /// The codes for the service file; empty where nothing is known.
    pub fn service_codes(&self) -> Result<ServiceCodes> {
        let [percent, fixed, language] = CODES;
        let code = |name| anyhow::Ok(self.setting(name)?.unwrap_or_default());
        Ok(ServiceCodes {
            reasons: Reasons {
                percent: code(percent)?,
                fixed: code(fixed)?,
            },
            language: code(language)?,
        })
    }

    /// Remembers the codes for the service file.
    pub fn save_service_codes(&self, codes: &ServiceCodes) -> Result<()> {
        let values = [
            &codes.reasons.percent,
            &codes.reasons.fixed,
            &codes.language,
        ];
        for (name, value) in CODES.into_iter().zip(values) {
            self.save_setting(name, value)?;
        }
        Ok(())
    }
}

fn insert(transaction: &Transaction<'_>, file: &NewOutput) -> Result<()> {
    let added = transaction.execute(
        "INSERT INTO output_file (name, kind, year, quarter, saved_on) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (kind, name) DO NOTHING",
        params![
            file.name,
            word(file.kind),
            file.quarter.year(),
            file.quarter.number(),
            file.day
        ],
    )?;
    ensure!(added == 1, "the app already has a file with this name");
    let id = transaction.last_insert_rowid();
    let mut add_line = transaction.prepare(
        "INSERT INTO output_line
         (file, condition, year, quarter, amount, replaces, invoiced_before, sap_before)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    let mut add_share = transaction.prepare("INSERT INTO output_share VALUES (?1, ?2, ?3, ?4)")?;
    for line in &file.lines {
        bill(transaction, id, line)?;
        add_line.execute(params![
            id,
            line.condition,
            line.quarter.year(),
            line.quarter.number(),
            line.amount.to_string(),
            line.replaces,
            line.before.map(|before| before.invoiced.to_string()),
            line.before.map(|before| before.sap.to_string()),
        ])?;
        let line_id = transaction.last_insert_rowid();
        for (position, share) in (0_i64..).zip(&line.shares) {
            add_share.execute(params![
                line_id,
                position,
                share.account,
                share.share.to_string()
            ])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn billed(condition: &str, number: u8) -> Result<Billed> {
        Ok(Billed {
            condition: condition.to_owned(),
            quarter: Quarter::new(2026, number).context("a valid quarter")?,
            amount: Decimal::new(1050, 2),
            replaces: true,
            before: Some(Before {
                invoiced: Decimal::ONE,
                sap: Decimal::ZERO,
            }),
            shares: vec![
                Share {
                    account: "8".to_owned(),
                    share: Decimal::new(4, 1),
                },
                Share {
                    account: "7".to_owned(),
                    share: Decimal::new(6, 1),
                },
            ],
        })
    }

    fn file(name: &str, lines: Vec<Billed>) -> Result<NewOutput> {
        let last = lines.iter().map(|line| line.quarter).max();
        Ok(NewOutput {
            name: name.to_owned(),
            kind: OutputKind::PriceReduction,
            quarter: last.context("no lines")?,
            day: 20_000,
            lines,
        })
    }

    #[test]
    fn test_save_outputs_keeps_every_line() -> Result<()> {
        let mut store = Store::in_memory()?;
        let later = file("b.xlsx", vec![billed("W-1", 3)?, billed("W-2", 1)?])?;
        let earlier = file("a.xlsx", vec![billed("W-1", 2)?])?;
        store.save_outputs(&[later.clone(), earlier.clone()])?;
        let found = store.outputs()?;
        let files: Vec<_> = found.iter().map(|output| output.file.clone()).collect();
        assert_eq!(files, [earlier, later], "the earliest quarter first");
        assert!(found.iter().all(|output| output.used));
        Ok(())
    }

    #[test]
    fn test_outputs_can_be_set_aside() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.save_outputs(&[file("a.xlsx", vec![billed("W-1", 3)?])?])?;
        let id = store.outputs()?.first().context("no file")?.id;
        for used in [false, true] {
            store.use_output(id, used)?;
            assert_eq!(
                store.outputs()?.first().map(|output| output.used),
                Some(used)
            );
        }
        Ok(())
    }

    #[test]
    fn test_save_outputs_refuses_a_file_it_has() -> Result<()> {
        let mut store = Store::in_memory()?;
        let one = file("a.xlsx", vec![billed("W-1", 3)?])?;
        store.save_outputs(std::slice::from_ref(&one))?;
        let new = file("b.xlsx", vec![billed("W-2", 3)?])?;
        let error = store
            .save_outputs(&[new, one])
            .err()
            .context("it was saved")?;
        assert!(format!("{error:#}").contains("a.xlsx"), "{error:#}");
        assert_eq!(store.outputs()?.len(), 1, "none of them");
        Ok(())
    }

    #[test]
    fn test_layouts_and_codes_are_replaced() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert_eq!(store.layouts()?, []);
        assert_eq!(store.service_codes()?, ServiceCodes::default());
        let layout = |kind, header: &str| Layout {
            kind,
            sheet: "Final".to_owned(),
            head: vec![
                vec![header.to_owned(), String::new()],
                vec!["x".to_owned(), "y".to_owned()],
            ],
        };
        store.save_layout(&layout(OutputKind::Service, "old"))?;
        store.save_layout(&layout(OutputKind::PriceReduction, "price"))?;
        store.save_layout(&layout(OutputKind::Service, "new"))?;
        assert_eq!(
            store.layouts()?,
            [
                layout(OutputKind::PriceReduction, "price"),
                layout(OutputKind::Service, "new")
            ]
        );
        let codes = ServiceCodes {
            reasons: Reasons {
                percent: "A".to_owned(),
                fixed: "B".to_owned(),
            },
            language: "EN".to_owned(),
        };
        store.save_service_codes(&codes)?;
        assert_eq!(store.service_codes()?, codes);
        Ok(())
    }

    #[test]
    fn test_outputs_name_an_unreadable_amount() -> Result<()> {
        let mut store = Store::in_memory()?;
        store.save_outputs(&[file("a.xlsx", vec![billed("W-1", 3)?])?])?;
        store
            .connection
            .execute("UPDATE output_line SET amount = 'much'", [])?;
        let error = store.outputs().err().context("it was read")?;
        assert_eq!(
            error.downcast_ref(),
            Some(&StoreError::BadAmount("much".to_owned()))
        );
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_outputs_return_what_was_saved(
            condition in ".{1,10}",
            number in 1_u8..=4,
            amount in (any::<i64>(), 0_u32..6),
            replaces in any::<bool>(),
            before in proptest::option::of((any::<i64>(), any::<i64>())),
            shares in proptest::collection::btree_map("[0-9]{1,6}", 1_i64..1_000_000, 0..5),
        ) {
            let saved = (|| {
                let line = Billed {
                    condition,
                    quarter: Quarter::new(2026, number).context("a valid quarter")?,
                    amount: Decimal::new(amount.0, amount.1),
                    replaces,
                    before: before.map(|(invoiced, sap)| Before {
                        invoiced: Decimal::new(invoiced, 2),
                        sap: Decimal::new(sap, 2),
                    }),
                    shares: shares
                        .into_iter()
                        .map(|(account, share)| Share { account, share: Decimal::new(share, 6) })
                        .collect(),
                };
                let mut store = Store::in_memory()?;
                store.save_outputs(&[file("a.xlsx", vec![line.clone()])?])?;
                let read = store.outputs()?.pop().context("no file")?.file.lines;
                anyhow::Ok((read, line))
            })();
            match saved {
                Ok((read, line)) => prop_assert_eq!(read, [line]),
                Err(error) => prop_assert!(false, "{error:#}"),
            }
        }
    }
}
