//! New conditions: prefilled from a contract and written as the workbook
//! expects them.

mod book;
mod change;
mod check;
mod kind;
mod numbers;
mod pasted;
mod prefill;
mod read;
mod replace;
mod reuse;
mod sheets;
mod sign;
mod span;
mod suppliers;
#[cfg(test)]
mod tests;
mod uses;
mod years;

use std::{
    collections::BTreeMap,
    fmt::{self, Display, Formatter},
};

use rust_decimal::Decimal;

pub(crate) use self::numbers::mentioned;
pub use self::{
    book::{EntryBook, EntryRow, read_entry_book},
    change::{CellChange, PlannedChange},
    check::{EntryCheck, EntryHint, EntryProblem},
    numbers::Numbers,
    pasted::{EntrySheet, Pasted, PastedCell, WrittenCell},
    sheets::{EntryFile, entry_file},
    sign::{SignedDraft, Signing},
    span::Span,
    years::read_workbook_year,
};
use crate::{calendar::day_text, contract::Offer, ticket::TicketLinks};

/// What the user fills in for a new condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryField {
    /// The condition's number.
    Number,
    /// Its supplier.
    Supplier,
    /// Its name.
    Description,
    /// The discount, amount or levels, such as "3%", "from 10%: 3%" or
    /// "from 1,000,000: 5,000".
    Grants,
    /// Whether the share rises evenly between two levels: "yes" or "no".
    Interpolated,
    /// Whether only the volume above the base counts: "yes" or "no".
    Incremental,
    /// The currency.
    Currency,
    /// The workbook's word for when it is invoiced.
    Invoicing,
    /// The day of a one-off condition.
    Due,
    /// The workbook's word for price reductions and services.
    Kind,
    /// "permanent" or "only" with a year.
    Validity,
    /// The contract's year.
    ContractYear,
    /// Its first day.
    From,
    /// Its last day.
    Until,
    /// Whether the contract is signed: "yes" or "no".
    Signed,
    /// The purchasing organisation.
    Organisation,
    /// The company that has the contract.
    Contractor,
    /// The supplier's number in SAP.
    SapNumber,
    /// Where its figures come from; "" if they are the supplier's purchases.
    Source,
    /// Which line of the manual figures it uses.
    Identifier,
    /// The ticket.
    Ticket,
    /// A remark, such as the number of the agreement.
    Comment,
    /// The condition it replaces, if any.
    Replaces,
}

impl EntryField {
    /// All of them, as a form shows them.
    pub const ALL: [Self; 23] = [
        Self::Number,
        Self::Supplier,
        Self::Description,
        Self::Grants,
        Self::Interpolated,
        Self::Incremental,
        Self::Currency,
        Self::Invoicing,
        Self::Due,
        Self::Kind,
        Self::Validity,
        Self::ContractYear,
        Self::From,
        Self::Until,
        Self::Signed,
        Self::Organisation,
        Self::Contractor,
        Self::SapNumber,
        Self::Source,
        Self::Identifier,
        Self::Ticket,
        Self::Comment,
        Self::Replaces,
    ];

    /// The name it is saved by.
    pub fn code(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Supplier => "supplier",
            Self::Description => "description",
            Self::Grants => "grants",
            Self::Interpolated => "interpolated",
            Self::Incremental => "incremental",
            Self::Currency => "currency",
            Self::Invoicing => "invoicing",
            Self::Due => "due",
            Self::Kind => "kind",
            Self::Validity => "validity",
            Self::ContractYear => "contract-year",
            Self::From => "from",
            Self::Until => "until",
            Self::Signed => "signed",
            Self::Organisation => "organisation",
            Self::Contractor => "contractor",
            Self::SapNumber => "sap-number",
            Self::Source => "source",
            Self::Identifier => "identifier",
            Self::Ticket => "ticket",
            Self::Comment => "comment",
            Self::Replaces => "replaces",
        }
    }

    /// The field with this code.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.code() == code)
    }

    /// Its name for the user.
    pub fn name(self) -> &'static str {
        match self {
            Self::Number => "Number",
            Self::Supplier => "Supplier",
            Self::Description => "Description",
            Self::Grants => "Grants",
            Self::Interpolated => "Interpolation",
            Self::Incremental => "Incremental",
            Self::Currency => "Currency",
            Self::Invoicing => "Invoicing",
            Self::Due => "Date of one-off",
            Self::Kind => "Kind",
            Self::Validity => "Validity",
            Self::ContractYear => "Contract year",
            Self::From => "Valid from",
            Self::Until => "Valid until",
            Self::Signed => "Signed",
            Self::Organisation => "Organisation",
            Self::Contractor => "Contractor",
            Self::SapNumber => "SAP number",
            Self::Source => "Figures from",
            Self::Identifier => "Line of figures",
            Self::Ticket => "Ticket",
            Self::Comment => "Comment",
            Self::Replaces => "Replaces",
        }
    }
}

/// A new condition as it was filled in so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntryDraft(BTreeMap<EntryField, String>);

impl EntryDraft {
    /// A field's text; `None` if nobody filled it in.
    pub fn get(&self, field: EntryField) -> Option<&str> {
        self.0.get(&field).map(String::as_str)
    }

    /// Fills in a field; "" is an answer too.
    pub fn set(&mut self, field: EntryField, text: &str) {
        self.0.insert(field, text.trim().to_owned());
    }

    /// Empties a field.
    pub fn clear(&mut self, field: EntryField) {
        self.0.remove(&field);
    }

    /// The fields that are filled in.
    pub fn iter(&self) -> impl Iterator<Item = (EntryField, &str)> {
        self.0.iter().map(|(field, text)| (*field, text.as_str()))
    }

    fn is(&self, field: EntryField, text: &str) -> bool {
        self.get(field) == Some(text)
    }
}

/// A cell to be written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum EntryCell {
    /// Nothing.
    #[default]
    Empty,
    /// A number.
    Number(Decimal),
    /// A share, shown in percent: typed as a number, Excel could take it for
    /// a hundredth of it.
    Share(Decimal),
    /// A text.
    Text(String),
    /// A ticket's key that opens the ticket.
    Link {
        /// The key.
        text: String,
        /// The address.
        url: String,
    },
    /// A day, counted from 1970-01-01.
    Day(u32),
}

impl EntryCell {
    /// A text that is a ticket's key as a link to it.
    pub(crate) fn linked(self, links: &TicketLinks) -> Self {
        match self {
            Self::Text(text) => match links.url(&text) {
                Some(url) => Self::Link { text, url },
                None => Self::Text(text),
            },
            cell => cell,
        }
    }

    fn is(&self, text: &str) -> bool {
        matches!(self, Self::Text(own) if own == text)
    }
}

impl Display for EntryCell {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => Ok(()),
            Self::Number(number) => write!(f, "{}", number.normalize()),
            Self::Share(share) => write!(f, "{}", Offer::Share(*share)),
            Self::Text(text) | Self::Link { text, .. } => f.write_str(text),
            Self::Day(day) => f.write_str(&day_text(*day)),
        }
    }
}
