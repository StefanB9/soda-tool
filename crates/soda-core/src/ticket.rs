//! The tickets that new conditions come from: what is known about them and
//! what has to be done.

mod export;
mod link;
mod no_entry;
mod overview;
mod rows;
mod step;
#[cfg(test)]
mod tests;
mod write;

use std::collections::BTreeMap;

pub use self::{
    export::read_ticket_export,
    link::{TicketLinks, read_ticket_links},
    no_entry::NoEntry,
    overview::{Overview, TakenOver, read_overview, take_over, tickets_of},
    rows::{TicketRow, read_ticket_rows},
    step::{Finished, TicketFacts, TicketStep, Todo, YearFacts},
    write::{OVERVIEW_HEAD, OverviewTicket, overview_rows},
};

/// A ticket as the ticket system exports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportedTicket {
    /// Its key, such as "ABC-12".
    pub key: String,
    /// What it is about.
    pub summary: String,
    /// The kind of agreement.
    pub kind: String,
    /// How far it is.
    pub status: String,
    /// The supplier as the ticket names it.
    pub supplier: String,
    /// What happens after the approval.
    pub post_process: String,
    /// The step for entering it.
    pub step: String,
}

/// How far a ticket is, as far as entering it is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The contract can still change.
    Early,
    /// The contract is approved, but not signed.
    Approved,
    /// The contract is signed.
    Signed,
    /// It was signed or cancelled.
    Closed,
}

impl ExportedTicket {
    /// How far it is. Unknown statuses count as early ones.
    pub fn stage(&self) -> Stage {
        match self.status.trim().to_lowercase().as_str() {
            "approved contract" => Stage::Approved,
            "post process" => Stage::Signed,
            "closed" => Stage::Closed,
            _ => Stage::Early,
        }
    }
}

/// The number at the end of a ticket's key.
pub fn ticket_number(key: &str) -> Option<u32> {
    let (letters, number) = key.trim().rsplit_once('-')?;
    let is_number = number.chars().all(|letter| letter.is_ascii_digit());
    (!letters.is_empty() && is_number).then(|| number.parse().ok())?
}

/// A colleague's check of a ticket's rows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TicketCheck {
    /// The day, counted from 1970-01-01, if it can be read.
    pub day: Option<u32>,
    /// What was written; "" if nothing.
    pub finding: String,
}

impl TicketCheck {
    /// True if the colleague found something. "All good" and "correct" say
    /// that there is nothing, unless a question or a number comes with them.
    pub fn has_finding(&self) -> bool {
        let text = self.finding.trim().to_lowercase();
        if text.is_empty() {
            return false;
        }
        let mut words = text.split(|letter: char| !letter.is_alphanumeric());
        let is_year = |word: &str| word.len() == 4 && word.starts_with("20");
        let has_number = words
            .clone()
            .any(|word| word.contains(|letter: char| letter.is_ascii_digit()) && !is_year(word));
        let is_negated = words.clone().any(|word| word == "not");
        let is_good = text.contains("all good") || words.any(|word| word == "correct");
        !is_good || is_negated || has_number || text.contains('?')
    }
}

/// What is known about a ticket in the workbook of a year.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TicketYear {
    /// Whether the last workbook had rows for it; `None` before the first one.
    pub had_rows: Option<bool>,
    /// The day its rows were entered, counted from 1970-01-01; `None` if they
    /// were there from the start.
    pub entered: Option<u32>,
    /// Whether the user or the contract says that the year needs rows.
    pub is_needed: bool,
}

/// What was entered about a ticket by hand.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TicketNotes {
    /// Whether it has conditions for the workbook; `None` if not decided.
    pub relevant: Option<bool>,
    /// Why it has none; `None` if it has or nobody said why.
    pub no_entry: Option<NoEntry>,
    /// Whether a closed ticket was cancelled; `None` if not decided.
    pub cancelled: Option<bool>,
    /// The day its rows were entered, counted from 1970-01-01.
    pub entered: Option<u32>,
    /// The user's comment.
    pub comment: String,
    /// The checks of the two colleagues.
    pub checks: [Option<TicketCheck>; 2],
    /// The user's answer to a finding.
    pub response: String,
    /// The day of the answer, counted from 1970-01-01.
    pub responded: Option<u32>,
    /// What is known about it in the workbooks of the years.
    pub years: BTreeMap<u16, TicketYear>,
}

impl TicketNotes {
    /// True if one of the colleagues checked it; they share the tickets.
    pub fn is_checked(&self) -> bool {
        self.checks.iter().any(Option::is_some)
    }

    /// True if a finding has no answer. With rows in several years there is
    /// more than one check, so an answer only counts for earlier findings.
    pub fn has_open_finding(&self) -> bool {
        let mut findings = self.checks.iter().flatten();
        let has_answer = !self.response.trim().is_empty();
        let had_rows = |own: &&TicketYear| own.had_rows == Some(true);
        let is_one_year = self.years.values().filter(had_rows).count() < 2;
        findings.any(|check| {
            let is_later = check.day.zip(self.responded).is_some_and(|(a, b)| a > b);
            check.has_finding() && (!has_answer || (is_later && !is_one_year))
        })
    }

    /// Notes on a day whether the workbook of a year has rows. The day is kept
    /// if the rows came since the last workbook. True if something changed.
    pub fn see_rows(&mut self, year: u16, has_rows: bool, day: u32) -> bool {
        let is_checked = self.is_checked();
        let own = self.years.entry(year).or_default();
        if own.had_rows == Some(has_rows) {
            return false;
        }
        if has_rows && (own.had_rows == Some(false) || own.is_needed) {
            own.entered = own.entered.or(Some(day));
            self.entered = self.entered.or(Some(day));
        } else if !has_rows && own.had_rows == Some(true) && is_checked {
            // Another ticket took them over.
            own.is_needed = false;
        }
        own.had_rows = Some(has_rows);
        true
    }

    /// Says which of some years need rows.
    pub fn set_needed(&mut self, years: &[u16], needed: &[u16]) {
        for year in years {
            self.years.entry(*year).or_default().is_needed = needed.contains(year);
        }
    }

    /// Takes over the checks that are new and names those that differ from the
    /// ones known: the first or second colleague's.
    pub fn merge_checks(&mut self, read: &[Option<TicketCheck>; 2]) -> Vec<usize> {
        let mut different = Vec::new();
        for (place, (own, read)) in self.checks.iter_mut().zip(read).enumerate() {
            match (&own, read) {
                (None, Some(read)) => *own = Some(read.clone()),
                (Some(known), Some(read)) if known != read => different.push(place),
                _ => {}
            }
        }
        different
    }
}
