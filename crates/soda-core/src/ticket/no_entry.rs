//! Tickets whose contracts have nothing for the workbook.

use super::TicketNotes;

/// Why a ticket has nothing to enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoEntry {
    /// The contract is not about conditions.
    OtherContract,
    /// The contract is about conditions, but none belongs into the workbook.
    Nothing,
}

impl NoEntry {
    /// All reasons.
    pub const ALL: [Self; 2] = [Self::OtherContract, Self::Nothing];

    /// The name in the database.
    pub fn code(self) -> &'static str {
        match self {
            Self::OtherContract => "other contract",
            Self::Nothing => "nothing",
        }
    }

    /// The reason with this name in the database.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.code() == code)
    }

    /// The reason in words, for the user and the colleagues.
    pub fn text(self) -> &'static str {
        match self {
            Self::OtherContract => "Not a condition agreement",
            Self::Nothing => "Nothing to enter",
        }
    }
}

impl TicketNotes {
    /// Says why there is nothing to enter, or takes that back. The day counts
    /// from 1970-01-01; it puts the ticket into the quarter's sheet.
    pub fn set_no_entry(&mut self, reason: Option<NoEntry>, day: u32) {
        self.no_entry = reason;
        self.relevant = reason.map(|_| false);
        if reason.is_some() {
            self.entered.get_or_insert(day);
        } else if !self.years.values().any(|own| own.had_rows == Some(true)) {
            self.entered = None;
        }
    }

    /// The comment for the colleagues, who also need the reason.
    pub(super) fn comment_with_reason(&self) -> String {
        let reason = self.no_entry.map(NoEntry::text).into_iter();
        let comment = Some(self.comment.as_str()).filter(|comment| !comment.is_empty());
        reason.chain(comment).collect::<Vec<_>>().join(": ")
    }
}
