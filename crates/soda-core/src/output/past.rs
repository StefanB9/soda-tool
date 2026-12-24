//! Reads files that went to accounting before: their layout and what they
//! billed.

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use super::{OutputKind, history::Billed, shares::Share};
use crate::{
    check::{header, number},
    error::CoreError,
    layout::{Formula, Grid, HEADER_ROWS, Value, text},
    quarter::Quarter,
};

/// The column with the conditions in each file.
const PRICE_ID: &str = "Condition ID SAP";
const SERVICE_ID: &str = "WKZ-ID";

/// How a file is laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Which file it is.
    pub kind: OutputKind,
    /// The sheet's name.
    pub sheet: String,
    /// The rows above the first line, all of the same length.
    pub head: Vec<Vec<String>>,
}

impl Layout {
    /// The position of the first column that has a header like this in any
    /// row, from 0.
    pub(super) fn find(&self, fits: impl Fn(&str) -> bool) -> Option<usize> {
        self.head
            .iter()
            .filter_map(|row| row.iter().position(|header| fits(header)))
            .min()
    }

    /// The position of a column by its header.
    pub(super) fn named(&self, name: &str) -> Result<usize, CoreError> {
        self.find(|header| header == name)
            .ok_or_else(|| CoreError::NoColumn(name.to_owned()))
    }

    /// The position of a column whose header ends like this.
    pub(super) fn ending(&self, end: &str) -> Result<usize, CoreError> {
        self.find(|header| header.ends_with(end))
            .ok_or_else(|| CoreError::NoColumn(end.to_owned()))
    }

    /// The position of the column with comments.
    pub(super) fn comment(&self) -> Result<usize, CoreError> {
        self.find(|header| header.starts_with("Comment"))
            .ok_or_else(|| CoreError::NoColumn("Comment".to_owned()))
    }
}

/// The order reasons of services.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reasons {
    /// For a percentage of a volume.
    pub percent: String,
    /// For a fixed amount.
    pub fixed: String,
}

/// A file that went to accounting before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastFile {
    /// Its layout.
    pub layout: Layout,
    /// The order reasons, if a formula in the file names them.
    pub reasons: Option<Reasons>,
    /// What it billed: one entry per condition and quarter.
    pub billed: Vec<Billed>,
}

impl PastFile {
    /// Reads a sheet; `None` if it is not laid out like one of the files.
    pub fn read(sheet: &str, grid: &impl Grid) -> Result<Option<Self>, CoreError> {
        let (last_row, last_column) = grid.size();
        let column = |name: &str| (1..=last_column).find(|&c| header(grid, 1, c) == name);
        let (kind, id) = match (column(PRICE_ID), column(SERVICE_ID)) {
            (Some(id), _) => (OutputKind::PriceReduction, id),
            (None, Some(id)) => (OutputKind::Service, id),
            (None, None) => return Ok(None),
        };
        let first =
            (2..=last_row.min(HEADER_ROWS)).find(|&row| condition(&text(grid, row, id)).is_some());
        // Without a readable line the headers end after the first row.
        let first = first.unwrap_or(2);
        let mut layout = Layout {
            kind,
            sheet: sheet.to_owned(),
            head: (1..first)
                .map(|row| (1..=last_column).map(|c| header(grid, row, c)).collect())
                .collect(),
        };
        // The checks of the old files stand right of the comments.
        let width = layout.comment()? + 1;
        for row in &mut layout.head {
            row.truncate(width);
        }
        let mut file = Self {
            reasons: None,
            billed: Vec::new(),
            layout,
        };
        file.lines(grid, id, first..=last_row)?;
        Ok(Some(file))
    }

    fn lines(
        &mut self,
        grid: &impl Grid,
        id: u32,
        rows: std::ops::RangeInclusive<u32>,
    ) -> Result<(), CoreError> {
        let layout = &self.layout;
        let at = |position: usize| u32::try_from(position + 1).unwrap_or(u32::MAX);
        let comment = at(layout.comment()?);
        let columns = match layout.kind {
            OutputKind::PriceReduction => [
                at(layout.ending("Cond.Net")?),
                at(layout.named("Sachkonto")?),
                at(layout.ending("PV Share")?),
            ],
            OutputKind::Service => [
                at(layout.named("Amount")?),
                at(layout.named("WKZ-Basis")?),
                at(layout.named("WKZ%")?),
            ],
        };
        let reason = layout.named("Order Reason").map(at).ok();
        let [amount, second, third] = columns;
        let hundred = Decimal::ONE_HUNDRED;
        let mut billed: BTreeMap<(Quarter, String), Billed> = BTreeMap::new();
        for row in rows {
            let id = text(grid, row, id);
            if id.is_empty() {
                continue;
            }
            let bad = |reason| CoreError::BadOutput { row, reason };
            let (condition, quarter) =
                condition(&id).ok_or(bad("no quarter in its condition ID"))?;
            let figure = |column| number(&grid.content(row, column).value);
            let mut share = None;
            let net = match layout.kind {
                OutputKind::PriceReduction => {
                    share = figure(third).map(|percent| Share {
                        account: text(grid, row, second),
                        share: percent / hundred,
                    });
                    figure(amount)
                }
                OutputKind::Service => match grid.content(row, amount).value {
                    Value::Number(number) => Some(number),
                    Value::Empty => figure(second)
                        .zip(figure(third))
                        .map(|(base, percent)| base * percent / hundred),
                    _ => None,
                },
            };
            let net = net.ok_or(bad("no amount"))?;
            if self.reasons.is_none()
                && let Some(Formula::Own(formula)) =
                    reason.and_then(|column| grid.content(row, column).formula)
            {
                self.reasons = reasons(&formula);
            }
            let key = (quarter, condition.to_owned());
            let entry = billed.entry(key).or_insert_with(|| Billed {
                condition: condition.to_owned(),
                quarter,
                amount: Decimal::ZERO,
                replaces: false,
                before: None,
                shares: Vec::new(),
            });
            entry.amount += net;
            entry.replaces |= text(grid, row, comment) == super::files::CANCEL;
            entry.shares.extend(share);
        }
        self.billed = billed
            .into_values()
            .map(|entry| Billed {
                amount: super::shares::cents(entry.amount),
                ..entry
            })
            .collect();
        Ok(())
    }
}

/// Splits `W-1/26Q3` into the condition and its quarter.
fn condition(id: &str) -> Option<(&str, Quarter)> {
    let (condition, quarter) = id.rsplit_once('/')?;
    let (year, number) = quarter.split_once('Q')?;
    if year.len() != 2 || condition.is_empty() {
        return None;
    }
    let quarter = Quarter::new(2000 + year.parse::<u16>().ok()?, number.parse().ok()?)?;
    Some((condition, quarter))
}

/// Reads the reasons from `IF(K4="","A","B")`.
fn reasons(formula: &str) -> Option<Reasons> {
    let parts: Vec<&str> = formula.split('"').collect();
    match parts.as_slice() {
        [start, "", ",", percent, ",", fixed, ")"] if start.starts_with("IF(") => Some(Reasons {
            percent: (*percent).to_owned(),
            fixed: (*fixed).to_owned(),
        }),
        _ => None,
    }
}
