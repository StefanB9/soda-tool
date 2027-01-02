//! What suppliers owe up to a month and have not been invoiced for.

mod closing;
mod missing;
mod proposals;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap};

use rust_decimal::Decimal;

use self::missing::{expected_share, missing};
pub use self::{
    closing::{
        Accounts, AccrualChange, Adjustment, Closing, ClosingLine, Counts, Decision, KeptLine,
        Parts, Source, SummaryLine, Totals, no_purchases, no_purchases_key,
    },
    missing::{Missing, MissingReports},
    proposals::{Draft, Estimate, ProposalSheets, Proposals},
};
use crate::{
    calculate::{Calculated, Calculation, Invoicing, Terms, Unit, results},
    calendar,
    output::{OutputBook, OutputItem, Period},
    quarter::Quarter,
};

/// The month up to which amounts are earned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Month {
    quarter: Quarter,
    number: u8,
}

impl Month {
    /// A month; `None` unless it is 1 to 12 of a year with quarters.
    pub fn new(year: u16, number: u8) -> Option<Self> {
        let quarter = Quarter::of_month(year, number)?;
        Some(Self { quarter, number })
    }

    /// Its year.
    pub fn year(self) -> u16 {
        self.quarter.year()
    }

    /// Its number, 1 to 12.
    pub fn number(self) -> u8 {
        self.number
    }

    /// The quarter it is in.
    pub fn quarter(self) -> Quarter {
        self.quarter
    }

    /// Its first and its last day, counted from 1970-01-01.
    pub fn days(self) -> Option<(u32, u32)> {
        Some((
            calendar::day(self.year(), self.number, 1)?,
            calendar::last_day(self.year(), self.number)?,
        ))
    }

    /// The share of a period's months that are over with it; whole months
    /// count, as in the workbook.
    fn share_of(self, period: Period) -> Option<Decimal> {
        let index = |day| {
            let (year, month, _) = calendar::date(day)?;
            Some(i64::from(year) * 12 + i64::from(month))
        };
        let (first, last) = (index(period.from)?, index(period.until)?);
        let now = i64::from(self.year()) * 12 + i64::from(self.number);
        let over = (now.min(last) - first + 1).max(0);
        Decimal::from(over).checked_div(Decimal::from(last - first + 1))
    }

    /// The same for its year.
    fn share_of_year(self) -> Decimal {
        Decimal::from(self.number) / Decimal::from(12)
    }
}

/// What is earned in euros; `None` where it cannot be calculated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Earned {
    /// With the level that is expected for the year.
    pub ifrs: Option<Decimal>,
    /// With the level that the purchases so far have reached.
    pub hgb: Option<Decimal>,
}

/// A condition's earned and invoiced amounts in euros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accrual {
    /// The condition's position in the book.
    pub condition: usize,
    /// False for a draft.
    pub signed: bool,
    /// What is earned up to the month.
    pub earned: Earned,
    /// Purchases that were never reported.
    pub missing: Option<Missing>,
    /// What was due up to its quarter; `None` if that is not known.
    pub due: Option<Decimal>,
    /// What was invoiced up to its quarter.
    pub invoiced: Decimal,
}

impl Accrual {
    /// Earned and not invoiced; below 0 if more was invoiced.
    pub fn open(&self) -> Earned {
        let open = |earned: Option<Decimal>| Some(earned? - self.invoiced);
        Earned {
            ifrs: open(self.earned.ifrs),
            hgb: open(self.earned.hgb),
        }
    }
}

impl Calculation {
    /// The conditions as if the year ended with this quarter: only its
    /// purchases and those before count.
    #[must_use]
    pub fn so_far(&self, quarter: Quarter) -> Self {
        let mut so_far = self.clone();
        for condition in &mut so_far.conditions {
            let (Some(terms), Some(rate)) = (&mut condition.terms, condition.rate) else {
                continue;
            };
            let later = usize::from(quarter.number());
            for volume in terms.volumes.iter_mut().skip(later) {
                *volume = Decimal::ZERO;
            }
            for entered in terms.entered.iter_mut().skip(later) {
                *entered = false;
            }
            terms.estimate = terms.volumes.iter().sum();
            // Growth typed in Excel is about the whole year.
            terms.growth = None;
            if condition.app.is_ok() {
                condition.app = Ok(results(terms, rate));
            }
        }
        so_far
    }
}

/// What a condition has earned up to a month. `so_far` is the same condition
/// from [`Calculation::so_far`] of the month's quarter; `period` is the one a
/// one-off is for. With `estimate`, purchases that were never reported count
/// as expected.
pub fn earned(
    year: &Calculated,
    so_far: &Calculated,
    period: Option<Period>,
    month: Month,
    estimate: bool,
) -> Earned {
    let Some(terms) = &year.terms else {
        return Earned::default();
    };
    // The value for the year is Excel's, as in all files.
    let expected = year.excel.value;
    let reached = so_far.app.as_ref().ok();
    let reached_value = reached.and_then(|reached| reached.value);
    let share = match terms.invoicing {
        Invoicing::OneOff(_) => period.and_then(|period| month.share_of(period)),
        _ => Some(month.share_of_year()),
    };
    let times = |amount: Option<Decimal>, share: Option<Decimal>| Some(amount? * share?);
    let earned = match (terms.discount_in, terms.invoicing) {
        (Unit::Amount, _) => Earned {
            ifrs: times(expected, share),
            hgb: times(reached_value, share),
        },
        (Unit::Percent, Invoicing::OneOff(_)) => {
            let base = terms.worth().base;
            let percent = reached.map(|reached| reached.percent.unwrap_or_default());
            let whole = percent.and_then(|percent| (base * percent).checked_div(year.rate?));
            Earned {
                ifrs: times(expected, share),
                hgb: times(whole, share),
            }
        }
        (Unit::Percent, _) => Earned {
            ifrs: times(
                expected,
                Some(if estimate {
                    expected_share(terms, month.quarter())
                } else {
                    bought(terms, month.quarter())
                }),
            ),
            hgb: reached_value,
        },
    };
    Earned {
        ifrs: earned.ifrs,
        // Fewer purchases than agreed earn nothing.
        hgb: earned.hgb.map(|amount| amount.max(Decimal::ZERO)),
    }
}

/// The share of the year's expected purchases made up to a quarter.
fn bought(terms: &Terms, quarter: Quarter) -> Decimal {
    let so_far: Decimal = terms
        .volumes
        .iter()
        .take(usize::from(quarter.number()))
        .sum();
    so_far.checked_div(terms.estimate).unwrap_or_default()
}

/// The accrual of every condition in the book. `year` and `so_far` are the
/// calculated conditions for the whole year and up to the month's quarter;
/// `items` has what was invoiced up to that quarter. Nothing is estimated for
/// the suppliers in `no_purchases`.
pub fn accruals(
    book: &OutputBook,
    year: &[Calculated],
    so_far: &[Calculated],
    items: &[OutputItem],
    month: Month,
    no_purchases: &BTreeSet<&str>,
) -> Vec<Accrual> {
    let by_id = |conditions: &[Calculated]| -> HashMap<String, usize> {
        conditions
            .iter()
            .enumerate()
            .map(|(index, condition)| (condition.id.clone(), index))
            .collect()
    };
    let (year_by_id, so_far_by_id) = (by_id(year), by_id(so_far));
    let mut billed: HashMap<usize, (Option<Decimal>, Decimal)> = HashMap::new();
    for item in items {
        if item.quarter <= month.quarter() {
            let (due, invoiced) = billed
                .entry(item.condition)
                .or_insert((Some(Decimal::ZERO), Decimal::ZERO));
            *due = due.zip(item.due).map(|(sum, due)| sum + due);
            *invoiced += item.invoiced.unwrap_or_default();
        }
    }
    book.conditions
        .iter()
        .enumerate()
        .filter_map(|(index, condition)| {
            let own = year.get(*year_by_id.get(&condition.id)?)?;
            let own_so_far = so_far.get(*so_far_by_id.get(&condition.id)?)?;
            let (due, invoiced) = billed
                .get(&index)
                .copied()
                .unwrap_or((Some(Decimal::ZERO), Decimal::ZERO));
            let euros = |amount: Decimal| {
                own.rate
                    .and_then(|rate| amount.checked_div(rate))
                    .unwrap_or(amount)
            };
            let estimated = !no_purchases.contains(condition.supplier.as_str());
            Some(Accrual {
                condition: index,
                signed: own.terms.as_ref().is_none_or(|terms| terms.signed),
                earned: earned(own, own_so_far, condition.period, month, estimated),
                missing: missing(own, month.quarter()).map(|missing| Missing {
                    estimated,
                    ..missing
                }),
                due: due.map(euros),
                invoiced: euros(invoiced),
            })
        })
        .collect()
}
