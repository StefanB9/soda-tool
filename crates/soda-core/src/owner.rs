//! Who holds a supplier's agreement, as a sales mapping names it.

use std::fmt;

use crate::{Contractor, PurchasingOrg};

/// The contractor, named directly or by the purchasing org that leads to it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Owner {
    /// The purchasing organisation.
    PurchasingOrg(PurchasingOrg),
    /// The contractor itself.
    Contractor(Contractor),
}

impl fmt::Display for Owner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PurchasingOrg(org) => write!(f, "{org}"),
            Self::Contractor(contractor) => write!(f, "{contractor}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::*;

    #[test]
    fn test_owner_display() -> Result<()> {
        assert_eq!(
            Owner::PurchasingOrg(PurchasingOrg::new("ORG1")?).to_string(),
            "ORG1"
        );
        assert_eq!(
            Owner::Contractor(Contractor::new("Retail AG")?).to_string(),
            "Retail AG"
        );
        Ok(())
    }
}
