//! The tickets that new conditions come from: what is known about them and
//! what has to be done.

mod export;
mod link;
mod no_entry;
mod overview;
mod rows;
#[cfg(test)]
mod tests;
mod write;

pub use self::{
    export::read_ticket_export,
    link::{TicketLinks, read_ticket_links},
    no_entry::NoEntry,
    overview::{Overview, TakenOver, read_overview, take_over, tickets_of},
    rows::{TicketRow, read_ticket_rows},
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
    /// Whether the last workbook had rows for it; `None` before the first one.
    pub had_rows: Option<bool>,
}

impl TicketNotes {
    /// True if one of the colleagues checked it; they share the tickets.
    pub fn is_checked(&self) -> bool {
        self.checks.iter().any(Option::is_some)
    }

    /// True if a finding has no answer.
    pub fn has_open_finding(&self) -> bool {
        let mut checks = self.checks.iter().flatten();
        self.response.trim().is_empty() && checks.any(TicketCheck::has_finding)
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

/// Why nothing is left to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finished {
    /// It has no conditions for the workbook.
    NoEntry(Option<NoEntry>),
    /// It was cancelled and has no draft left.
    Cancelled,
    /// Its rows were entered and checked.
    Checked,
}

/// What has to be done about a ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Todo {
    /// The contract is not approved yet.
    TooEarly,
    /// Its conditions belong into the workbook as drafts.
    EnterDraft,
    /// Its conditions belong into the workbook as signed.
    EnterSigned,
    /// Its drafts are signed.
    NowSigned,
    /// The user has to say what closing it meant.
    SignedOrCancelled,
    /// Its drafts have to go.
    DeleteDrafts,
    /// It is entered in the app and still has to get into the workbook.
    Transfer,
    /// Its drafts wait for the signature.
    AwaitSignature,
    /// A colleague has to check its rows.
    Check,
    /// A finding needs an answer.
    Answer,
    /// It has rows although there is nothing to enter.
    HasRows,
    /// Nothing.
    Done(Finished),
}

/// What decides about the next step.
#[derive(Debug, Clone, Copy)]
pub struct TicketFacts<'a> {
    /// How far it is; `None` if the export does not have it.
    pub stage: Option<Stage>,
    /// What was entered by hand.
    pub notes: &'a TicketNotes,
    /// Its signed rows in the workbook.
    pub signed: usize,
    /// Its drafts in the workbook.
    pub drafts: usize,
    /// The drafts among them about which the app already knows what to do.
    pub decided: usize,
    /// Its new rows in the app that the workbook does not have.
    pub planned: usize,
}

impl TicketFacts<'_> {
    /// The next step.
    pub fn todo(&self) -> Todo {
        let notes = self.notes;
        if notes.relevant == Some(false) {
            return if self.signed + self.drafts + self.planned > 0 {
                Todo::HasRows
            } else {
                Todo::Done(Finished::NoEntry(notes.no_entry))
            };
        }
        if notes.has_open_finding() {
            return Todo::Answer;
        }
        let has_drafts = self.drafts > 0;
        if (has_drafts && self.decided >= self.drafts) || self.planned > 0 {
            return Todo::Transfer;
        }
        if notes.cancelled == Some(true) {
            return if has_drafts {
                Todo::DeleteDrafts
            } else {
                Todo::Done(Finished::Cancelled)
            };
        }
        let is_undecided =
            self.stage == Some(Stage::Closed) && notes.cancelled.is_none() && self.signed == 0;
        if has_drafts {
            return match self.stage {
                None | Some(Stage::Early | Stage::Approved) => Todo::AwaitSignature,
                Some(_) if is_undecided => Todo::SignedOrCancelled,
                Some(_) => Todo::NowSigned,
            };
        }
        // Another ticket can have taken over the rows since.
        if notes.is_checked() {
            return Todo::Done(Finished::Checked);
        }
        if self.signed > 0 {
            return Todo::Check;
        }
        match self.stage {
            None | Some(Stage::Early) => Todo::TooEarly,
            Some(Stage::Approved) => Todo::EnterDraft,
            Some(_) if is_undecided => Todo::SignedOrCancelled,
            Some(_) => Todo::EnterSigned,
        }
    }
}
