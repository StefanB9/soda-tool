//! What is still to be billed.

use std::collections::{BTreeSet, HashMap, HashSet};

use rust_decimal::Decimal;

use super::{
    OutputKind,
    history::{Billed, Entry, Invoiced, invoiced, is_rounding},
    period::Period,
    read::{OutputBook, OutputCondition, of_quarter},
    shares::{Tidied, cents, tidy},
};
use crate::quarter::Quarter;

/// A condition's amount for a quarter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputItem {
    /// The condition's position in the book.
    pub condition: usize,
    /// The quarter it is for.
    pub quarter: Quarter,
    /// What is to be invoiced in cents; `None` for an error.
    pub due: Option<Decimal>,
    /// What was invoiced before.
    pub invoiced: Option<Decimal>,
    /// What the files say, if SAP shows something else.
    pub mismatch: Option<Decimal>,
    /// Where it stands.
    pub state: Progress,
}

/// Where an amount stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// It can go into a file.
    Open(Billing),
    /// Something has to be settled first.
    Held(Hold),
    /// It is invoiced.
    Done,
}

/// What a file would say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Billing {
    /// Always more than 0.
    pub amount: Decimal,
    /// True if it cancels what was invoiced before.
    pub replaces: bool,
    /// The days it is for.
    pub period: Period,
    /// The workbook's period, if it is another one.
    pub workbook_period: Option<Period>,
    /// The accounts; empty for a service.
    pub split: Tidied,
}

/// Why an amount cannot go into a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The workbook shows an error.
    Error,
    /// The app and Excel differ, and nobody accepted it.
    Unconfirmed,
    /// It is invoiced outside the files.
    Manual,
    /// The supplier has no number in SAP.
    NoSapNumber,
    /// The amount is below 0.
    Negative,
    /// It was invoiced, but nothing is due any more.
    NothingLeft,
    /// It is not known which days it is for.
    NoPeriod,
    /// The workbook is set to another quarter, so its split does not fit.
    OtherQuarter(Quarter),
    /// The workbook does not spread it over accounts.
    NoSplit,
    /// The shares add up to this instead of 1.
    Shares(Decimal),
}

/// Everything due up to `quarter` within its year, in the workbook's order,
/// the earlier quarters of a condition first. `files` has what each file
/// billed, the oldest first; `doubted` names the conditions whose amounts are
/// not confirmed.
pub fn items(
    book: &OutputBook,
    quarter: Quarter,
    files: &[Vec<Billed>],
    doubted: &BTreeSet<String>,
) -> Vec<OutputItem> {
    let history = history(book, files);
    let mut items = Vec::new();
    for (index, condition) in book.conditions.iter().enumerate() {
        for quarter in quarter.earlier_in_year().chain([quarter]) {
            let sap = of_quarter(&condition.invoiced, quarter).unwrap_or_default();
            let entries = history.get(&(condition.id.as_str(), quarter));
            let before = invoiced(entries.map_or(&[], Vec::as_slice), sap);
            let due = of_quarter(&condition.due, quarter).flatten().map(cents);
            if before.is_none() && due.is_some_and(|due| due.is_zero()) {
                continue;
            }
            let state = match due {
                None => Progress::Held(Hold::Error),
                Some(due) => {
                    let doubted = doubted.contains(&condition.id);
                    state(book, condition, quarter, due, before.as_ref(), doubted)
                }
            };
            items.push(OutputItem {
                condition: index,
                quarter,
                due,
                invoiced: before.as_ref().map(|before| before.amount),
                mismatch: before.as_ref().and_then(|before| before.mismatch),
                state,
            });
        }
    }
    items
}

/// The lines of each condition and quarter, the oldest first.
fn history<'a>(
    book: &OutputBook,
    files: &'a [Vec<Billed>],
) -> HashMap<(&'a str, Quarter), Vec<Entry<'a>>> {
    let in_sap: HashSet<(&str, Quarter)> = book
        .conditions
        .iter()
        .flat_map(|condition| {
            book.quarter
                .of_year()
                .zip(condition.invoiced)
                .filter(|(_, amount)| !amount.is_zero())
                .map(|(quarter, _)| (condition.id.as_str(), quarter))
        })
        .collect();
    let mut history: HashMap<_, Vec<Entry<'a>>> = HashMap::new();
    for lines in files {
        // A file has late lines for earlier quarters, too.
        let own = lines.iter().map(|line| line.quarter).max();
        let posted = lines.iter().any(|line| {
            Some(line.quarter) == own && in_sap.contains(&(line.condition.as_str(), line.quarter))
        });
        for line in lines {
            let key = (line.condition.as_str(), line.quarter);
            history.entry(key).or_default().push(Entry { line, posted });
        }
    }
    history
}

fn state(
    book: &OutputBook,
    condition: &OutputCondition,
    quarter: Quarter,
    due: Decimal,
    before: Option<&Invoiced<'_>>,
    doubted: bool,
) -> Progress {
    let change = before.map(|before| cents(due - before.amount));
    if change.is_some_and(is_rounding) {
        return Progress::Done;
    }
    let hold = if doubted {
        Some(Hold::Unconfirmed)
    } else if condition.manual {
        Some(Hold::Manual)
    } else if condition.recipient.is_empty() || condition.sap_number.is_empty() {
        Some(Hold::NoSapNumber)
    } else if due.is_sign_negative() {
        Some(Hold::Negative)
    } else if due.is_zero() {
        Some(Hold::NothingLeft)
    } else {
        None
    };
    if let Some(hold) = hold {
        return Progress::Held(hold);
    }
    let service = condition.kind == OutputKind::Service;
    let replaces = change.is_some_and(|change| service || change.is_sign_negative());
    let own = condition
        .invoicing
        .and_then(|invoicing| Period::of(invoicing, quarter));
    let workbook = condition.period;
    let known = condition.invoicing.is_some();
    let Some(period) = own.or(workbook.filter(|_| known)) else {
        return Progress::Held(Hold::NoPeriod);
    };
    let split = if service {
        Tidied::default()
    } else {
        match split(book.quarter, condition, quarter, before) {
            Ok(split) => split,
            Err(hold) => return Progress::Held(hold),
        }
    };
    Progress::Open(Billing {
        amount: change.filter(|_| !replaces).unwrap_or(due),
        replaces,
        period,
        // The workbook shows the period of its own quarter only.
        workbook_period: workbook.filter(|workbook| quarter == book.quarter && *workbook != period),
        split,
    })
}

/// The accounts of an amount: the workbook's, or those of an earlier file.
fn split(
    workbook: Quarter,
    condition: &OutputCondition,
    quarter: Quarter,
    before: Option<&Invoiced<'_>>,
) -> Result<Tidied, Hold> {
    let earlier = before.map_or(&[][..], |before| before.shares);
    let own = quarter == workbook && !condition.shares.is_empty();
    let split = if own {
        tidy(&condition.shares)
    } else if !earlier.is_empty() {
        tidy(earlier)
    } else if quarter == workbook {
        return Err(Hold::NoSplit);
    } else {
        return Err(Hold::OtherQuarter(quarter));
    };
    if split.is_complete() {
        Ok(split)
    } else if split.total.is_zero() {
        Err(Hold::NoSplit)
    } else {
        Err(Hold::Shares(split.total))
    }
}
