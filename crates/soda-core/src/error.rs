//! Domain errors of the core.

/// Recoverable, matchable errors of the core.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// An input failed validation.
    #[error("invalid input: {0}")]
    InvalidInput(String),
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
}
