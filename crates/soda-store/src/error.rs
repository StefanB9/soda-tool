//! Errors the store reports for requests it cannot carry out.

use thiserror::Error;

/// A request the store refuses.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum StoreError {
    /// A write without a user to record.
    #[error("the user name is blank")]
    BlankActor,
    /// A source name the store does not know.
    #[error("unknown source {0:?}")]
    UnknownSource(String),
    /// A batch without rows: it would replace months with nothing.
    #[error("the batch has no rows")]
    EmptyBatch,
    /// A figure with neither a value nor a weight.
    #[error("a figure needs a value, a weight or both")]
    EmptyFigure,
    /// An adjustment to replace that is not current.
    #[error("no current adjustment {0}")]
    UnknownAdjustment(i64),
    /// A base measured in tonnes that has no tonnes source.
    #[error("{0:?} bases have no tonnes to import")]
    NoTonnes(soda_core::BaseKind),
    /// A stored value that does not read back, such as a damaged amount.
    #[error("stored {what} is unreadable: {value:?}")]
    Corrupt {
        /// What was read.
        what: &'static str,
        /// The stored text.
        value: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_store_error_display() {
        assert_eq!(StoreError::BlankActor.to_string(), "the user name is blank");
        assert_eq!(
            StoreError::UnknownSource("x".to_owned()).to_string(),
            "unknown source \"x\""
        );
        assert_eq!(StoreError::EmptyBatch.to_string(), "the batch has no rows");
        assert_eq!(
            StoreError::NoTonnes(soda_core::BaseKind::Purchases).to_string(),
            "Purchases bases have no tonnes to import"
        );
        assert_eq!(
            StoreError::EmptyFigure.to_string(),
            "a figure needs a value, a weight or both"
        );
        assert_eq!(
            StoreError::UnknownAdjustment(4).to_string(),
            "no current adjustment 4"
        );
        assert_eq!(
            StoreError::Corrupt {
                what: "amount",
                value: "x".to_owned()
            }
            .to_string(),
            "stored amount is unreadable: \"x\""
        );
    }
}
