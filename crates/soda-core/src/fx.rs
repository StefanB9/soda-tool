//! Exchange-rate vocabulary.

use std::{fmt, str::FromStr};

use crate::CoreError;

/// Whether a published rate may still change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateStatus {
    /// Published ahead of the final figure.
    Provisional,
    /// Final: a provisional rate never replaces it.
    Final,
}

impl RateStatus {
    /// Reads `final` / `f` or `provisional` / `p` / `preliminary` /
    /// `vorläufig`, in any case.
    pub fn from_word(word: &str) -> Option<Self> {
        match word.trim().to_lowercase().as_str() {
            "final" | "f" => Some(Self::Final),
            "provisional" | "p" | "preliminary" | "vorläufig" => Some(Self::Provisional),
            _ => None,
        }
    }

    /// `provisional` or `final`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Provisional => "provisional",
            Self::Final => "final",
        }
    }
}

impl fmt::Display for RateStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RateStatus {
    type Err = CoreError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::from_word(text)
            .ok_or_else(|| CoreError::InvalidInput(format!("not a rate status: {text:?}")))
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::*;

    #[test]
    fn test_rate_status_words() {
        for (word, status) in [
            ("final", Some(RateStatus::Final)),
            ("F", Some(RateStatus::Final)),
            ("provisional", Some(RateStatus::Provisional)),
            ("p", Some(RateStatus::Provisional)),
            ("preliminary", Some(RateStatus::Provisional)),
            ("vorläufig", Some(RateStatus::Provisional)),
            ("maybe", None),
        ] {
            assert_eq!(RateStatus::from_word(word), status, "{word}");
        }
    }

    #[test]
    fn test_rate_status_round_trips_through_text() -> Result<()> {
        for status in [RateStatus::Provisional, RateStatus::Final] {
            assert_eq!(status.to_string().parse::<RateStatus>()?, status);
        }
        assert!("maybe".parse::<RateStatus>().is_err());
        Ok(())
    }
}
