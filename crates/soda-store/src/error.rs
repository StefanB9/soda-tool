//! Reasons why the database cannot be used.

use thiserror::Error;

/// Why the database cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StoreError {
    /// A newer version of the app has changed the database.
    #[error("the database belongs to a newer version of soda (format {0})")]
    Newer(i64),
    /// The file is no database or cannot be read completely.
    #[error("the database is damaged: {0}")]
    Damaged(String),
    /// A saved rule makes no sense.
    #[error("the saved rule for \"{0}\" cannot be read")]
    BadRule(String),
    /// A saved choice for supplier reports makes no sense.
    #[error("the saved choice \"{0}\" for a supplier report cannot be read")]
    BadChoice(String),
    /// An accepted finding makes no sense.
    #[error("the accepted finding \"{0}\" cannot be read")]
    BadFinding(String),
    /// A figure of a checked copy makes no sense.
    #[error("the saved figure \"{0}\" of a checked copy cannot be read")]
    BadFigure(String),
    /// A recorded level or maximum makes no sense.
    #[error("the recorded amount \"{0}\" cannot be read")]
    BadAmount(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_store_error_messages_name_the_cause() {
        assert_eq!(
            StoreError::Newer(9).to_string(),
            "the database belongs to a newer version of soda (format 9)"
        );
        assert_eq!(
            StoreError::Damaged("page 3".to_owned()).to_string(),
            "the database is damaged: page 3"
        );
        assert_eq!(
            StoreError::BadRule("Autoship".to_owned()).to_string(),
            "the saved rule for \"Autoship\" cannot be read"
        );
        assert_eq!(
            StoreError::BadChoice("tax".to_owned()).to_string(),
            "the saved choice \"tax\" for a supplier report cannot be read"
        );
        assert_eq!(
            StoreError::BadFinding("period".to_owned()).to_string(),
            "the accepted finding \"period\" cannot be read"
        );
        assert_eq!(
            StoreError::BadFigure("much".to_owned()).to_string(),
            "the saved figure \"much\" of a checked copy cannot be read"
        );
        assert_eq!(
            StoreError::BadAmount("much".to_owned()).to_string(),
            "the recorded amount \"much\" cannot be read"
        );
    }
}
