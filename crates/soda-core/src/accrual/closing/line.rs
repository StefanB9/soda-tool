//! The amounts of a closing.

use std::ops::AddAssign;

use rust_decimal::Decimal;

use super::Counts;
use crate::{
    accrual::{Earned, Missing},
    output::{OutputKind, cents},
};

/// Where a line of a closing comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// A signed condition.
    Condition,
    /// A condition that is not signed.
    Draft,
    /// A supplier's estimate above or below the recorded conditions.
    Estimate,
    /// The user.
    Adjustment,
}

/// One amount of a closing, in euros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosingLine {
    /// What identifies it, for decisions and comparisons.
    pub key: String,
    /// Where it comes from.
    pub source: Source,
    /// The number of the company.
    pub company: String,
    /// The kind; `None` if nobody knows.
    pub kind: Option<OutputKind>,
    /// The supplier.
    pub supplier: String,
    /// The condition's number; empty if there is none.
    pub condition: String,
    /// What it is for.
    pub description: String,
    /// What is earned up to the month.
    pub earned: Earned,
    /// Purchases that were never reported.
    pub missing: Option<Missing>,
    /// What was due by then; `None` if nothing can be invoiced or it is not
    /// known.
    pub due: Option<Decimal>,
    /// What was invoiced.
    pub invoiced: Decimal,
    /// Where it counts.
    pub counts: Counts,
    /// The user's note or reason.
    pub note: String,
}

/// An amount for each standard, in euros and whole cents.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    /// Under IFRS.
    pub ifrs: Decimal,
    /// Under HGB.
    pub hgb: Decimal,
}

impl AddAssign for Totals {
    fn add_assign(&mut self, other: Self) {
        self.ifrs += other.ifrs;
        self.hgb += other.hgb;
    }
}

/// What is earned and not invoiced, by whether it is due.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Parts {
    /// Due, so an invoice is still to be written.
    pub to_invoice: Totals,
    /// Not due yet.
    pub accrual: Totals,
}

impl Parts {
    /// Both together.
    pub fn total(&self) -> Totals {
        let mut total = self.to_invoice;
        total += self.accrual;
        total
    }
}

impl AddAssign for Parts {
    fn add_assign(&mut self, other: Self) {
        self.to_invoice += other.to_invoice;
        self.accrual += other.accrual;
    }
}

/// The accruals of a supplier on an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryLine {
    /// The number of the company.
    pub company: String,
    /// The kind, which decides the account.
    pub kind: OutputKind,
    /// The supplier.
    pub supplier: String,
    /// The amounts.
    pub parts: Parts,
}

impl ClosingLine {
    /// Earned and not invoiced, whether it counts or not.
    pub fn open(&self) -> Earned {
        let open = |earned: Option<Decimal>| earned.map(|earned| cents(earned - self.invoiced));
        Earned {
            ifrs: open(self.earned.ifrs),
            hgb: open(self.earned.hgb),
        }
    }

    /// What is accrued.
    pub fn totals(&self) -> Totals {
        let open = self.open();
        // Without an account an amount cannot be booked.
        let counted = |counts: bool, open: Option<Decimal>| {
            open.filter(|_| counts && self.kind.is_some())
                .unwrap_or_default()
        };
        Totals {
            ifrs: counted(self.counts.ifrs, open.ifrs),
            hgb: counted(self.counts.hgb, open.hgb),
        }
    }

    /// What is accrued, by whether it is due. What is due counts only as far
    /// as it is earned, and only in the direction of what is open.
    pub fn parts(&self) -> Parts {
        let total = self.totals();
        let due = self.due.map(|due| cents(due - self.invoiced));
        let to_invoice = |open: Decimal| match due {
            Some(due) if due.is_sign_negative() == open.is_sign_negative() => {
                if due.abs() < open.abs() { due } else { open }
            }
            _ => Decimal::ZERO,
        };
        let to_invoice = Totals {
            ifrs: to_invoice(total.ifrs),
            hgb: to_invoice(total.hgb),
        };
        Parts {
            to_invoice,
            accrual: Totals {
                ifrs: total.ifrs - to_invoice.ifrs,
                hgb: total.hgb - to_invoice.hgb,
            },
        }
    }

    /// True if it should count, but its amount or kind is not known.
    pub fn is_unknown(&self) -> bool {
        let open = self.open();
        (self.counts.ifrs && open.ifrs.is_none())
            || (self.counts.hgb && open.hgb.is_none())
            || (self.counts != Counts::default() && self.kind.is_none())
    }
}
