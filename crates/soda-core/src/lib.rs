//! The rules for filling a workbook's figures: no files, no window, no clock.

mod address;
mod amount;
mod calendar;
mod error;
mod layout;
mod propose;
mod quarter;
mod query;
mod rates;
mod row;
mod rule;
mod suggest;
mod template;
mod twice;

use rust_decimal::Decimal;

pub use crate::{
    amount::AmountFormula,
    error::CoreError,
    layout::{AutoshipRows, Content, Formula, Grid, Value, read_rows},
    propose::{ByHand, Drift, NewFigure, Proposal, Status, propose},
    quarter::Quarter,
    query::QueryResult,
    rates::{QuarterRates, Rates},
    row::{AutoshipRow, Figure, RowKey},
    rule::{Decision, MatchKey, PriceBasis, Rule},
    suggest::{Evidence, NameMatch, Suggestion, suggest},
    template::for_year,
    twice::counted_twice,
};

/// True if two amounts differ by at most one cent.
pub(crate) fn same_amount(a: Decimal, b: Decimal) -> bool {
    (a - b).abs() <= Decimal::new(1, 2)
}
