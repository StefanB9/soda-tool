//! The workbook's autoshipment rows.

use rust_decimal::Decimal;

use crate::{amount::AmountFormula, quarter::Quarter};

/// Identifies a row whatever its position: rows move between copies.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowKey {
    /// The supplier's number in the workbook.
    pub supplier_id: String,
    /// The row's description.
    pub description: String,
}

/// What a quarter's cell holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Figure {
    /// Nothing.
    #[default]
    Empty,
    /// A typed amount.
    Number(Decimal),
    /// A formula built around the amount from the query.
    Amount(AmountFormula),
    /// Something the app must not touch: another formula, a text, an error.
    Protected,
}

impl Figure {
    /// The amount from the query, before any conversion.
    pub fn amount(&self) -> Option<Decimal> {
        match self {
            Self::Number(amount) => Some(*amount),
            Self::Amount(formula) => Some(formula.amount()),
            Self::Empty | Self::Protected => None,
        }
    }
}

/// A row that takes its figures from the query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoshipRow {
    /// The row's number in the sheet.
    pub row: u32,
    /// Its lasting identity.
    pub key: RowKey,
    /// The supplier's name.
    pub supplier: String,
    /// The currency the row is kept in, such as "EUR".
    pub currency: String,
    /// The figures of the first to fourth quarter.
    pub figures: [Figure; 4],
}

impl AutoshipRow {
    /// True if the row takes a share of a total that another row takes the
    /// rest of.
    pub(crate) fn is_split(&self) -> bool {
        self.figures
            .iter()
            .any(|figure| matches!(figure, Figure::Amount(AmountFormula::Split { .. })))
    }

    /// A quarter's figure.
    pub fn figure(&self, quarter: Quarter) -> &Figure {
        const EMPTY: &Figure = &Figure::Empty;
        self.figures
            .get(usize::from(quarter.number()) - 1)
            .unwrap_or(EMPTY)
    }
}
