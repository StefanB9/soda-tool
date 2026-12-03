//! Domain errors of the core.

use crate::Currency;

/// Recoverable, matchable errors of the core.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// An input failed validation.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// A currency code is not one the engine supports.
    #[error("unknown currency: {0}")]
    UnknownCurrency(String),
    /// Arithmetic combined amounts in two different currencies.
    #[error("currency mismatch: {left} vs {right}")]
    CurrencyMismatch {
        /// The currency of the left operand.
        left: Currency,
        /// The currency of the right operand.
        right: Currency,
    },
    /// A calculation exceeded the range of a decimal.
    #[error("arithmetic overflow")]
    Overflow,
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

    #[test]
    fn test_core_error_currency_mismatch_display() -> anyhow::Result<()> {
        let error = CoreError::CurrencyMismatch {
            left: Currency::from_code("EUR")?,
            right: Currency::from_code("USD")?,
        };
        assert_eq!(error.to_string(), "currency mismatch: EUR vs USD");
        Ok(())
    }

    #[test]
    fn test_core_error_overflow_display() {
        assert_eq!(CoreError::Overflow.to_string(), "arithmetic overflow");
    }
}
