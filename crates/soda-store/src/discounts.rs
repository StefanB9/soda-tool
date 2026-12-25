//! The discounts the user has seen, to notice new ones.

use anyhow::{Context, Result};
use rust_decimal::Decimal;
use soda_core::KnownDiscounts;

use crate::Store;

const READ: &str = "cannot read the known discounts";
const SAVE: &str = "cannot remember a discount";

impl Store {
    /// The discounts each condition is known to have, the latest last.
    pub fn known_discounts(&self) -> Result<KnownDiscounts> {
        let mut statement = self
            .connection
            .prepare("SELECT condition, percent FROM known_discount ORDER BY id")
            .context(READ)?;
        let mut rows = statement.query([]).context(READ)?;
        let mut known = KnownDiscounts::new();
        while let Some(row) = rows.next().context(READ)? {
            let percent: String = row.get(1).context(READ)?;
            let percent = percent.parse().context(READ)?;
            let condition = row.get(0).context(READ)?;
            known.entry(condition).or_default().push(percent);
        }
        Ok(known)
    }

    /// Remembers discounts as the latest of their conditions.
    pub fn save_discounts(&mut self, discounts: &[(String, Decimal)]) -> Result<()> {
        let transaction = self.connection.transaction().context(SAVE)?;
        {
            let mut statement = transaction
                .prepare(
                    "INSERT OR REPLACE INTO known_discount (condition, percent) VALUES (?1, ?2)",
                )
                .context(SAVE)?;
            for (condition, percent) in discounts {
                statement
                    .execute([condition, &percent.normalize().to_string()])
                    .context(SAVE)?;
            }
        }
        transaction.commit().context(SAVE)
    }

    /// Forgets that a condition had a discount.
    pub fn forget_discount(&self, condition: &str, percent: Decimal) -> Result<()> {
        self.connection
            .execute(
                "DELETE FROM known_discount WHERE condition = ?1 AND percent = ?2",
                [condition, &percent.normalize().to_string()],
            )
            .context("cannot forget the discount")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_discounts_are_kept_with_the_latest_last() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert!(store.known_discounts()?.is_empty());
        let (low, high) = (Decimal::new(2, 2), Decimal::new(20, 2));
        let of = |condition: &str, percent| (condition.to_owned(), percent);
        store.save_discounts(&[of("W-1", low), of("W-2", low), of("W-1", high)])?;
        let known = |all: &[(&str, &[Decimal])]| -> KnownDiscounts {
            let own = |(condition, percents): &(&str, &[Decimal])| {
                ((*condition).to_owned(), percents.to_vec())
            };
            all.iter().map(own).collect()
        };
        let both = known(&[("W-1", &[low, high]), ("W-2", &[low])]);
        assert_eq!(store.known_discounts()?, both);
        // Seen again, it is the latest.
        store.save_discounts(&[of("W-1", low)])?;
        let turned = known(&[("W-1", &[high, low]), ("W-2", &[low])]);
        assert_eq!(store.known_discounts()?, turned);
        store.forget_discount("W-1", high)?;
        let forgotten = known(&[("W-1", &[low]), ("W-2", &[low])]);
        assert_eq!(store.known_discounts()?, forgotten);
        Ok(())
    }
}
