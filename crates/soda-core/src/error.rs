//! Domain errors of the core.

/// Recoverable, matchable errors of the core.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// An input failed validation.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// A currency code is not one the engine supports.
    #[error("unknown currency: {0}")]
    UnknownCurrency(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_core_error_invalid_input_display() {
        assert_eq!(
            CoreError::InvalidInput("empty name".to_owned()).to_string(),
            "invalid input: empty name"
        );
    }

    #[test]
    fn test_core_error_unknown_currency_display() {
        assert_eq!(
            CoreError::UnknownCurrency("XYZ".to_owned()).to_string(),
            "unknown currency: XYZ"
        );
    }
}
