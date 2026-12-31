//! What has to be done about a ticket, for each year's workbook.

use super::{NoEntry, Stage, TicketNotes};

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
    /// The year's workbook has to be opened to go on.
    OpenWorkbook,
    /// Nothing.
    Done(Finished),
}

impl Todo {
    /// The place among the steps of a ticket; the first one matters most.
    fn rank(self) -> u8 {
        match self {
            Self::Answer | Self::HasRows => 0,
            Self::SignedOrCancelled => 1,
            Self::NowSigned | Self::DeleteDrafts => 2,
            Self::EnterSigned | Self::EnterDraft => 3,
            Self::Transfer => 4,
            Self::Check => 5,
            Self::AwaitSignature => 6,
            Self::TooEarly => 7,
            Self::OpenWorkbook => 8,
            Self::Done(_) => 9,
        }
    }
}

/// The next step in the workbook of a year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TicketStep {
    /// The year; `None` if it is the only one or does not matter.
    pub year: Option<u16>,
    /// What has to be done.
    pub todo: Todo,
}

/// A ticket in the opened workbook of a year.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct YearFacts {
    /// The year.
    pub year: u16,
    /// Its signed rows in the workbook.
    pub signed: usize,
    /// Its drafts in the workbook.
    pub drafts: usize,
    /// The drafts among them about which the app already knows what to do.
    pub decided: usize,
    /// Its new rows in the app that the workbook does not have.
    pub planned: usize,
}

impl YearFacts {
    fn has_rows(&self) -> bool {
        self.signed + self.drafts + self.planned > 0
    }
}

/// What decides about the next steps.
#[derive(Debug, Clone, Copy)]
pub struct TicketFacts<'a> {
    /// How far it is; `None` if the export does not have it.
    pub stage: Option<Stage>,
    /// What was entered by hand.
    pub notes: &'a TicketNotes,
    /// The opened workbooks, the oldest first.
    pub years: &'a [YearFacts],
}

impl TicketFacts<'_> {
    /// The steps that matter, one for each year that needs rows; those that
    /// are not finished come first, by their urgency. There is always one.
    pub fn steps(&self) -> Vec<TicketStep> {
        let notes = self.notes;
        let alone = |todo| vec![TicketStep { year: None, todo }];
        if notes.relevant == Some(false) {
            let has_rows = self.years.iter().any(YearFacts::has_rows);
            return alone(if has_rows {
                Todo::HasRows
            } else {
                Todo::Done(Finished::NoEntry(notes.no_entry))
            });
        }
        if notes.has_open_finding() {
            return alone(Todo::Answer);
        }
        let needs = |year: u16| notes.years.get(&year).is_some_and(|own| own.is_needed);
        let open = self.years.iter();
        let open = open.filter(|own| own.has_rows() || needs(own.year));
        let mut steps: Vec<(u16, Todo)> = open.map(|own| (own.year, self.todo_of(own))).collect();
        let is_open = |year: u16| self.years.iter().any(|own| own.year == year);
        let closed = notes.years.iter().filter(|(year, _)| !is_open(**year));
        let closed = closed.filter(|(_, own)| own.is_needed || own.had_rows == Some(true));
        steps.extend(closed.map(|(year, _)| {
            let todo = if self.is_covered(*year) {
                Todo::Done(Finished::Checked)
            } else {
                Todo::OpenWorkbook
            };
            (*year, todo)
        }));
        if steps.is_empty() {
            return alone(self.todo_of(&YearFacts::default()));
        }
        let has_years = steps.len() > 1 || self.years.len() > 1;
        steps.sort_by_key(|(year, todo)| (todo.rank(), *year));
        let steps = steps.into_iter().map(|(year, todo)| TicketStep {
            // Only the year says which file is missing.
            year: (has_years || todo == Todo::OpenWorkbook).then_some(year),
            todo,
        });
        steps.collect()
    }

    /// True if a check was about the rows of a year. Rows that were entered
    /// after it need another one if it can have been about another year's.
    fn is_covered(&self, year: u16) -> bool {
        let notes = self.notes;
        let own = notes.years.get(&year);
        // Rows that another ticket took over since were checked as well.
        let had_rows = own.is_some_and(|own| own.had_rows == Some(true) || own.entered.is_some());
        if !notes.is_checked() || (!had_rows && own.is_some_and(|own| own.is_needed)) {
            return false;
        }
        let others = notes.years.iter().filter(|(other, _)| **other != year);
        let has_others = others
            .into_iter()
            .any(|(_, own)| own.had_rows == Some(true) || own.entered.is_some());
        let Some(entered) = own.and_then(|own| own.entered).filter(|_| has_others) else {
            return true;
        };
        let mut checks = notes.checks.iter().flatten();
        checks.any(|check| check.day.is_none_or(|day| day >= entered))
    }

    /// The next step in one workbook.
    fn todo_of(&self, own: &YearFacts) -> Todo {
        let notes = self.notes;
        let has_drafts = own.drafts > 0;
        if (has_drafts && own.decided >= own.drafts) || own.planned > 0 {
            return Todo::Transfer;
        }
        if notes.cancelled == Some(true) {
            return if has_drafts {
                Todo::DeleteDrafts
            } else {
                Todo::Done(Finished::Cancelled)
            };
        }
        // A signed row of any year tells what closing it meant.
        let has_signed = self.years.iter().any(|one| one.signed > 0);
        let is_undecided =
            self.stage == Some(Stage::Closed) && notes.cancelled.is_none() && !has_signed;
        if has_drafts {
            return match self.stage {
                None | Some(Stage::Early | Stage::Approved) => Todo::AwaitSignature,
                Some(_) if is_undecided => Todo::SignedOrCancelled,
                Some(_) => Todo::NowSigned,
            };
        }
        // Another ticket can have taken over the rows since.
        if self.is_covered(own.year) {
            return Todo::Done(Finished::Checked);
        }
        if own.signed > 0 {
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
