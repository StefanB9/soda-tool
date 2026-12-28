//! What the review shows for one row.

use rust_decimal::Decimal;
use soda_core::{ByHand, Decision, NewFigure, Proposal, Status};

/// The state of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// Nothing in the query fits.
    NoRule,
    /// The rule is only a suggestion.
    Unconfirmed,
    /// Another row takes the same sales.
    Twice,
    /// The user has to enter the figure.
    ByHand(ByHand),
    /// The query has nothing for the row, but the cell has a figure.
    Missing,
    /// The query has nothing for the row, and the cell is empty.
    NoSales,
    /// The cell is empty and can be filled.
    Ready,
    /// The cell holds something else.
    Differs,
    /// The cell holds the query's amount.
    Same,
    /// The user does not want it filled.
    Skipped,
}

/// The lists of the review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    /// Rows that need the user.
    ToDo,
    /// Empty cells that can be filled.
    Ready,
    /// Cells with another figure.
    Differs,
    /// Cells that hold the query's amount.
    Same,
    /// Every row.
    All,
}

impl Tab {
    /// Every list, in the order shown.
    pub(crate) const ALL: [Self; 5] = [
        Self::ToDo,
        Self::Ready,
        Self::Differs,
        Self::Same,
        Self::All,
    ];
}

/// A row's state and figures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    /// The state.
    pub(crate) state: State,
    /// The confirmed decision, or else the suggested one.
    pub(crate) decision: Option<Decision>,
    /// The comparison with the query by that decision's rule.
    pub(crate) proposal: Option<Proposal>,
    /// The new amount's change from the quarter before, in percent.
    pub(crate) change: Option<Decimal>,
    /// The figure will be written.
    pub(crate) ticked: bool,
}

/// From this change on, in percent, a figure is worth a second look.
const LARGE_CHANGE: i64 = 25;

/// A change in percent, unless there was nothing before.
pub(crate) fn change(previous: Decimal, amount: Decimal) -> Option<Decimal> {
    let change = (amount - previous) * Decimal::ONE_HUNDRED;
    Some(change.checked_div(previous)?.round_dp(1))
}

/// True if a change in percent is worth a second look.
pub(crate) fn is_large(change: Option<Decimal>) -> bool {
    change.is_some_and(|change| change.abs() > Decimal::from(LARGE_CHANGE))
}

impl Line {
    /// A row's line; `tick` is what the user chose, if anything.
    pub(super) fn new(
        decision: Option<Decision>,
        confirmed: bool,
        twice: bool,
        proposal: Option<Proposal>,
        tick: Option<bool>,
    ) -> Self {
        let state = match (
            &decision,
            proposal.as_ref().map(|proposal| &proposal.status),
        ) {
            (None, _) => State::NoRule,
            (Some(_), _) if !confirmed => State::Unconfirmed,
            (Some(_), None) => State::Skipped,
            (_, Some(Status::Fill(_) | Status::Differs(_))) if twice => State::Twice,
            (_, Some(Status::NotInQuery)) => State::Missing,
            (_, Some(Status::NoSales(_))) => State::NoSales,
            (_, Some(Status::Same)) => State::Same,
            (_, Some(Status::Fill(_))) => State::Ready,
            (_, Some(Status::Differs(_))) => State::Differs,
            (_, Some(Status::ByHand(reason))) => State::ByHand(*reason),
        };
        let change = proposal.as_ref().and_then(|proposal| {
            let previous = proposal.previous?;
            change(previous, proposal.amount?)
        });
        let mut line = Self {
            state,
            decision,
            proposal,
            change,
            ticked: false,
        };
        line.ticked = line.new_figure().is_some() && tick.unwrap_or(state == State::Ready);
        line
    }

    /// The figure that can be written into the cell.
    pub(crate) fn new_figure(&self) -> Option<&NewFigure> {
        match self.proposal.as_ref().map(|proposal| &proposal.status) {
            _ if self.state == State::Unconfirmed => None,
            Some(Status::Fill(new) | Status::Differs(new) | Status::NoSales(new)) => Some(new),
            _ => None,
        }
    }

    /// True if the figure changed a lot since the quarter before.
    pub(crate) fn is_large_change(&self) -> bool {
        is_large(self.change)
    }

    /// True if the row belongs in the list.
    pub(crate) fn is_in(&self, tab: Tab) -> bool {
        match tab {
            Tab::ToDo => match self.state {
                State::NoRule
                | State::Unconfirmed
                | State::Twice
                | State::ByHand(_)
                | State::Missing
                | State::NoSales => true,
                State::Ready | State::Differs | State::Same | State::Skipped => false,
            },
            Tab::Ready => self.state == State::Ready,
            Tab::Differs => self.state == State::Differs,
            Tab::Same => self.state == State::Same,
            Tab::All => true,
        }
    }
}
