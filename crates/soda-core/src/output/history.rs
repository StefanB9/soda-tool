//! What was invoiced before.

use rust_decimal::Decimal;

use super::shares::Share;
use crate::{quarter::Quarter, same_amount};

/// What a file bills for a condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Billed {
    /// The condition's number, without the quarter.
    pub condition: String,
    /// The quarter it is for.
    pub quarter: Quarter,
    /// In the condition's currency.
    pub amount: Decimal,
    /// True if it cancels everything billed before.
    pub replaces: bool,
    /// What was known when the app wrote it; `None` for older files.
    pub before: Option<Before>,
    /// The accounts it is spread over; none for a service.
    pub shares: Vec<Share>,
}

/// What was invoiced before a line was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Before {
    /// What counted as invoiced.
    pub invoiced: Decimal,
    /// What SAP showed.
    pub sap: Decimal,
}

/// What counts as invoiced for a condition and quarter.
pub(super) struct Invoiced<'a> {
    pub(super) amount: Decimal,
    /// What the files say, if SAP counts and says something else.
    pub(super) mismatch: Option<Decimal>,
    /// The accounts of the latest line.
    pub(super) shares: &'a [Share],
}

/// A line and whether SAP can already show it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Entry<'a> {
    pub(super) line: &'a Billed,
    /// True if SAP shows something for the quarter its file is about.
    pub(super) posted: bool,
}

/// Follows the lines of one condition and quarter, the oldest first, and
/// compares them with what SAP shows. `None` if nothing was invoiced.
pub(super) fn invoiced<'a>(entries: &[Entry<'a>], sap: Decimal) -> Option<Invoiced<'a>> {
    // What the files add up to, and whether SAP lacks the latest line.
    let mut files: Option<(Decimal, bool)> = None;
    for Entry { line, posted } in entries {
        let start = match (line.before, files) {
            _ if line.replaces => Decimal::ZERO,
            (Some(before), _) => before.invoiced,
            // SAP has everything but this line.
            (None, _) if !posted && !sap.is_zero() => sap,
            (None, files) => files.map_or(Decimal::ZERO, |(sum, _)| sum),
        };
        let pending = line
            .before
            .map_or(!posted, |before| same_amount(before.sap, sap));
        files = Some((start + line.amount, pending));
    }
    let shares = entries.last().map_or(&[][..], |entry| &entry.line.shares);
    let (amount, mismatch) = match files {
        Some((sum, pending)) if pending || sap.is_zero() => (sum, None),
        None if sap.is_zero() => return None,
        files => {
            let sum = files.map(|(sum, _)| sum);
            (sap, sum.filter(|sum| !is_rounding(*sum - sap)))
        }
    };
    Some(Invoiced {
        amount,
        mismatch,
        shares,
    })
}

/// True if a difference comes from rounding each account's line.
pub(super) fn is_rounding(difference: Decimal) -> bool {
    difference.abs() <= Decimal::new(5, 2)
}
