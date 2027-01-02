//! What SAP has posted: invoices by condition and quarter, and accruals.

mod cutoff;
mod links;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rust_decimal::Decimal;

pub use self::{
    cutoff::{CutOff, LatePosting},
    links::{SplitLink, follow_links},
};
use crate::{
    accrual::Month,
    calendar,
    check::{EXCEL_TO_1970, number},
    entry::mentioned,
    error::CoreError,
    headers::Headers,
    layout::{Grid, Value, text},
    output::{OutputBook, is_rounding},
    quarter::Quarter,
};

/// The header of the column that names the condition and its quarter.
const TEXT: &str = "Document Header Text";

/// Everything posted, added up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Postings {
    /// The day of the latest posting, counted from 1970-01-01.
    pub last_day: u32,
    /// What was invoiced, by day of posting.
    pub invoiced: Vec<SapInvoiced>,
    /// The accruals of a quarter's closing.
    pub booked: Vec<SapAccrual>,
    /// The latest year's postings that are neither.
    pub loose: Vec<SapLoose>,
    /// Every condition number that a text names, whatever the year.
    pub numbers: BTreeSet<String>,
}

/// What was invoiced for a condition and quarter in one currency on a day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SapInvoiced {
    /// The condition's number.
    pub condition: String,
    /// The quarter it is for.
    pub quarter: Quarter,
    /// The day of posting, counted from 1970-01-01.
    pub day: u32,
    /// The invoices' currency.
    pub currency: String,
    /// In that currency.
    pub amount: Decimal,
    /// The same in euros.
    pub euros: Decimal,
}

/// Accruals booked for a quarter within a month; below 0 if released.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SapAccrual {
    /// The quarter they are for.
    pub quarter: Quarter,
    /// The month of posting.
    pub month: Month,
    /// The account.
    pub account: String,
    /// Euros.
    pub euros: Decimal,
}

/// Postings whose text names neither a condition nor a quarter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SapLoose {
    /// Their text.
    pub text: String,
    /// The account.
    pub account: String,
    /// How many there are.
    pub count: u32,
    /// Euros.
    pub euros: Decimal,
}

/// A quarter at the end of a text, such as "Q3".
fn quarter_number(text: &str) -> Option<u8> {
    let number = text.strip_prefix('Q')?;
    (number.len() == 1).then(|| number.parse().ok()).flatten()
}

/// The condition and quarter of a text such as "W-1/26Q3".
fn condition(text: &str) -> Option<(&str, Quarter)> {
    let (id, quarter) = text.rsplit_once('/')?;
    let (year, number) = (quarter.get(..2)?, quarter.get(2..)?);
    let year: u16 = year.parse().ok()?;
    let quarter = Quarter::new(2000 + year, quarter_number(number)?)?;
    (!id.is_empty()).then_some((id, quarter))
}

/// The quarter of a text such as "Bonus Q3": the latest one before the end of
/// the posting's quarter.
fn closing_quarter(text: &str, posted: Quarter) -> Option<Quarter> {
    let (_, number) = text.rsplit_once(' ')?;
    let number = quarter_number(number)?;
    let earlier = u16::from(number > posted.number());
    Quarter::new(posted.year() - earlier, number)
}

impl Postings {
    /// True if a sheet has a column that names the conditions.
    pub fn is_sheet(grid: &impl Grid) -> bool {
        Headers::read(grid, 1).find(TEXT).is_some()
    }

    /// Adds up the postings of a sheet. Amounts taken from suppliers are
    /// posted below 0 and are above 0 here.
    pub fn read(grid: &impl Grid) -> Result<Self, CoreError> {
        let headers = Headers::read(grid, 1);
        let header = headers.named(TEXT)?;
        let day = headers.named("Posting Date")?;
        let amount = headers.named("Amount in Doc. Curr.")?;
        let currency = headers.named("Document Currency")?;
        let euros = headers.named("Amount in Local Currency")?;
        let local = headers.named("Local Currency")?;
        let account = headers.named("G/L Account")?;

        let mut last_day = 0;
        let mut invoiced: BTreeMap<_, (Decimal, Decimal)> = BTreeMap::new();
        let mut booked: BTreeMap<_, Decimal> = BTreeMap::new();
        let mut loose: BTreeMap<_, (u32, Decimal)> = BTreeMap::new();
        let mut numbers = BTreeSet::new();
        for row in 2..=grid.size().0 {
            let value = |column| grid.content(row, column).value;
            let columns = [header, day, amount, euros];
            if columns.iter().all(|&column| value(column) == Value::Empty) {
                continue;
            }
            let bad = |reason| CoreError::BadPosting { row, reason };
            let posted = number(&value(day))
                .and_then(|day| u32::try_from(day.trunc()).ok())
                .and_then(|day| day.checked_sub(EXCEL_TO_1970));
            let posted = posted.ok_or(bad("no posting date"))?;
            let known = |column| number(&value(column)).ok_or(bad("no amount"));
            let (amount, euros) = (-known(amount)?, -known(euros)?);
            if text(grid, row, local) != "EUR" {
                return Err(bad("a local currency other than EUR"));
            }
            let month = calendar::date(posted)
                .and_then(|(year, month, _)| Month::new(year, month))
                .ok_or(bad("no posting date"))?;
            last_day = last_day.max(posted);
            let (words, account) = (text(grid, row, header), text(grid, row, account));
            numbers.extend(mentioned(&words));
            if let Some((id, quarter)) = condition(&words) {
                let sum = invoiced
                    .entry((id.to_owned(), quarter, text(grid, row, currency), posted))
                    .or_default();
                sum.0 += amount;
                sum.1 += euros;
            } else if let Some(quarter) = closing_quarter(&words, month.quarter()) {
                *booked.entry((quarter, month, account)).or_default() += euros;
            } else {
                let sum = loose.entry((month.year(), words, account)).or_default();
                sum.0 += 1;
                sum.1 += euros;
            }
        }
        let (year, _, _) = calendar::date(last_day)
            .filter(|_| last_day > 0)
            .ok_or(CoreError::NoPostings)?;
        Ok(Self {
            last_day,
            numbers,
            invoiced: invoiced
                .into_iter()
                .map(
                    |((condition, quarter, currency, day), (amount, euros))| SapInvoiced {
                        condition,
                        quarter,
                        day,
                        currency,
                        amount,
                        euros,
                    },
                )
                .collect(),
            booked: booked
                .into_iter()
                .map(|((quarter, month, account), euros)| SapAccrual {
                    quarter,
                    month,
                    account,
                    euros,
                })
                .collect(),
            loose: loose
                .into_iter()
                .filter(|((posted, ..), (_, euros))| *posted == year && !euros.is_zero())
                .map(|((_, text, account), (count, euros))| SapLoose {
                    text,
                    account,
                    count,
                    euros,
                })
                .collect(),
        })
    }

    /// Adds the condition numbers of a text that is no posting.
    pub fn add_numbers(&mut self, text: &str) {
        self.numbers.extend(mentioned(text));
    }

    /// What was accrued for a quarter at the end of each month with
    /// postings, less what was released.
    pub fn accrued(&self, quarter: Quarter) -> Vec<(Month, Decimal)> {
        let mut months: BTreeMap<Month, Decimal> = BTreeMap::new();
        for one in self.booked.iter().filter(|one| one.quarter == quarter) {
            *months.entry(one.month).or_default() += one.euros;
        }
        let mut sum = Decimal::ZERO;
        months
            .into_iter()
            .map(|(month, euros)| {
                sum += euros;
                (month, sum)
            })
            .collect()
    }

    /// The invoices of the book's year that count for none of its conditions.
    pub fn without_condition(&self, book: &OutputBook, links: &[SplitLink]) -> Vec<SapInvoiced> {
        self.invoiced_where(book, links, |_, currency| currency.is_none())
    }

    /// The invoices of the book's year in another currency than the condition
    /// they count for.
    pub fn in_other_currency(&self, book: &OutputBook, links: &[SplitLink]) -> Vec<SapInvoiced> {
        self.invoiced_where(book, links, |one, currency| {
            currency.is_some_and(|currency| currency != one.currency)
        })
    }

    /// The invoices of the book's year that fit, given the currency of the
    /// condition they count for.
    fn invoiced_where(
        &self,
        book: &OutputBook,
        links: &[SplitLink],
        fits: impl Fn(&SapInvoiced, Option<&str>) -> bool,
    ) -> Vec<SapInvoiced> {
        let currencies: HashMap<&str, &str> = book
            .conditions
            .iter()
            .map(|condition| (condition.id.as_str(), condition.currency.as_str()))
            .collect();
        self.sums()
            .into_iter()
            .filter(|one| {
                let id = links::target(links, &one.condition, one.quarter);
                one.quarter.year() == book.quarter.year()
                    && !is_rounding(one.euros)
                    && fits(one, currencies.get(id).copied())
            })
            .collect()
    }
}
