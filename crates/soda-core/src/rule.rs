//! How a workbook row finds its figure in the query result.

/// The price a figure is based on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PriceBasis {
    /// The price the customer paid.
    Sales,
    /// The list price.
    List,
    /// The supplier's net 1 price.
    Net1,
}

impl PriceBasis {
    /// Every basis.
    pub const ALL: [Self; 3] = [Self::Sales, Self::List, Self::Net1];

    /// The basis a row's description names, such as "Autoship - List Price".
    pub fn from_description(description: &str) -> Option<Self> {
        description
            .split(|c: char| !c.is_alphanumeric())
            .find_map(|word| match word.to_lowercase().as_str() {
                "sales" => Some(Self::Sales),
                "list" => Some(Self::List),
                "net" | "net1" => Some(Self::Net1),
                _ => None,
            })
    }
}

/// Which lines of the query result belong to a row. Capital and small
/// letters count as equal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MatchKey {
    /// All lines of a manufacturer.
    Manufacturer(String),
    /// All lines of a supplier.
    Supplier(String),
    /// The lines of a manufacturer bought from one supplier.
    Both {
        /// The manufacturer.
        manufacturer: String,
        /// The supplier.
        supplier: String,
    },
}

/// A row's rule.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Rule {
    /// The lines that count.
    pub key: MatchKey,
    /// The total to take.
    pub basis: PriceBasis,
}

/// What the user decided for a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Fill it by this rule.
    Use(Rule),
    /// Leave it as it is.
    Skip,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_price_basis_reads_the_description() {
        for (description, basis) in [
            ("Autoship - Sales Price", Some(PriceBasis::Sales)),
            (
                "Agent -> Brand UK - Autoship Sales",
                Some(PriceBasis::Sales),
            ),
            ("USD - Autoship List Price", Some(PriceBasis::List)),
            ("Autoship - Net I Price", Some(PriceBasis::Net1)),
            ("Agent -> Brand - Autoship Net1", Some(PriceBasis::Net1)),
            ("Autoship - Internet Listed", None),
            ("Autoship", None),
        ] {
            assert_eq!(
                PriceBasis::from_description(description),
                basis,
                "{description}"
            );
        }
    }
}
