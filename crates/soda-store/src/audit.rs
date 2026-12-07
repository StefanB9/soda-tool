//! Who writes to the store, and when.

use jiff::Timestamp;

use crate::StoreError;

/// The current time, as a trait so tests use a fixed one.
pub trait Clock {
    /// Now.
    fn now(&self) -> Timestamp;
}

/// The system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

/// The user recorded as the author of each write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor(String);

impl Actor {
    /// A user name; blank names are refused.
    pub fn new(name: impl AsRef<str>) -> Result<Self, StoreError> {
        let name = name.as_ref().trim();
        if name.is_empty() {
            return Err(StoreError::BlankActor);
        }
        Ok(Self(name.to_owned()))
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::*;

    #[test]
    fn test_actor_trims_and_refuses_blank_names() -> Result<()> {
        assert_eq!(Actor::new("  jane ")?.as_str(), "jane");
        assert!(matches!(Actor::new(" "), Err(StoreError::BlankActor)));
        Ok(())
    }

    #[test]
    fn test_system_clock_moves_forward() {
        let clock = SystemClock;
        let first = clock.now();
        assert!(clock.now() >= first);
    }
}
