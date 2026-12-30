//! Compares signed contracts with the workbook's conditions.

mod book;
mod columns;
mod compare;
mod matching;
mod once;
mod parse;
#[cfg(test)]
mod tests;
mod values;

use rust_decimal::Decimal;
use thiserror::Error;

pub use self::{
    book::{ContractBook, ContractRow, read_contract_book, suggest_contract_supplier},
    columns::{ColumnChoices, ContractColumn, TermColumns},
    compare::{
        Aspect, ContractCheck, ContractChoices, ContractCondition, ContractDifference, MatchedRow,
        Matching, compare_contract,
    },
    matching::same_name,
    once::Once,
    parse::read_contracts,
};
pub(crate) use self::{
    matching::{mentions, plain},
    values::{amount, dates, day_of, share},
};
use crate::{
    calculate::{Invoicing, Level, Unit},
    output::OutputKind,
};

/// Text without a gap in it. Positions are in points, 1/72 inch.
#[derive(Debug, Clone, PartialEq)]
pub struct ContractCell {
    /// Where it starts.
    pub left: f64,
    /// Where it ends.
    pub right: f64,
    /// The text; a letter that cannot be read is U+FFFD.
    pub text: String,
}

impl ContractCell {
    fn center(&self) -> f64 {
        f64::midpoint(self.left, self.right)
    }
}

/// Cells at the same height, from left to right.
#[derive(Debug, Clone, PartialEq)]
pub struct ContractLine {
    /// The distance from the page's first line.
    pub top: f64,
    /// The cells.
    pub cells: Vec<ContractCell>,
}

/// A page's lines from top to bottom.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContractPage {
    /// The lines.
    pub lines: Vec<ContractLine>,
}

/// Why a contract cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ContractError {
    /// It has no text.
    #[error("the pages are only pictures, such as a scan, so the text cannot be read")]
    NoText,
    /// The conditions can be on a page without text.
    #[error("no conditions were found, and some pages are only pictures, such as a scan")]
    Pictures,
    /// It lacks a part of the template.
    #[error("this is not the usual template: \"{0}\" is missing")]
    OtherLayout(&'static str),
    /// Its font does not say which letters it shows.
    #[error("some letters of the conditions cannot be read")]
    Letters,
}

/// What the supplier grants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// A share of the purchases, such as 0.02 for 2%.
    Share(Decimal),
    /// An amount.
    Amount(Decimal),
    /// A share or an amount that depends on the level reached.
    Levels {
        /// What the levels are measured in: volume or growth.
        levels_in: Unit,
        /// What is granted: shares or amounts.
        discount_in: Unit,
        /// The levels, the lowest first.
        levels: Vec<Level>,
    },
}

/// A condition that is invoiced separately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractTerm {
    /// Its name in the contract.
    pub name: String,
    /// The products it is for; `None` for all.
    pub range: Option<String>,
    /// What is granted.
    pub offer: Offer,
    /// Its currency.
    pub currency: String,
    /// When it is invoiced, if that is clear.
    pub invoicing: Option<Invoicing>,
    /// Price reduction or service, if a footnote says so.
    pub kind: Option<OutputKind>,
    /// The share rises evenly between two levels.
    pub interpolated: bool,
    /// A footnote gives it a period of its own.
    pub own_period: bool,
    /// The contract's lines about it.
    pub words: Vec<String>,
    /// The columns of the table that it was printed for.
    pub columns: TermColumns,
    /// The invoice date, if it is a part of a supplementary agreement that is
    /// invoiced once.
    pub once: Option<Once>,
    /// The contract's words about something that has to be reached first.
    pub limit: Option<String>,
}

/// What a supplementary agreement says about itself. It adds conditions to a
/// contract that stays valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Supplement {
    /// Its number.
    pub number: Option<String>,
}

/// What a contract says about conditions that are invoiced separately.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contract {
    /// Which of the tables with conditions in its file it is, from 1.
    pub part: u32,
    /// The supplier's name.
    pub supplier: Option<String>,
    /// Its first day, counted from 1970-01-01.
    pub from: Option<u32>,
    /// Its last day, counted from 1970-01-01.
    pub until: Option<u32>,
    /// It goes on for another year unless someone ends it.
    pub extended: bool,
    /// If it is a supplementary agreement: what that says about itself.
    pub supplement: Option<Supplement>,
    /// The conditions, from top to bottom.
    pub terms: Vec<ContractTerm>,
    /// Text with figures that the user has to read.
    pub to_read: Vec<String>,
    /// The columns with values, from left to right.
    pub columns: Vec<ContractColumn>,
}
