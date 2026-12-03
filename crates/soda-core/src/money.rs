//! Exact amounts of money in one currency.

use std::{fmt, ops::Neg};

use rust_decimal::{Decimal, RoundingStrategy};

use crate::{CoreError, Currency};

/// An exact amount in one currency, kept at full precision until it is booked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money {
    amount: Decimal,
    currency: Currency,
}

impl Money {
    /// An amount in a currency.
    pub fn new(amount: Decimal, currency: Currency) -> Self {
        Self { amount, currency }
    }

    /// Nothing, in a currency.
    pub fn zero(currency: Currency) -> Self {
        Self::new(Decimal::ZERO, currency)
    }

    /// The amount, at full precision.
    pub fn amount(self) -> Decimal {
        self.amount
    }

    /// The currency.
    pub fn currency(self) -> Currency {
        self.currency
    }

    /// Whether the amount is zero.
    pub fn is_zero(self) -> bool {
        self.amount.is_zero()
    }

    /// The sum; the currencies must match.
    pub fn checked_add(self, other: Self) -> Result<Self, CoreError> {
        let currency = self.same_currency(other)?;
        let amount = self
            .amount
            .checked_add(other.amount)
            .ok_or(CoreError::Overflow)?;
        Ok(Self::new(amount, currency))
    }

    /// The difference; the currencies must match.
    pub fn checked_sub(self, other: Self) -> Result<Self, CoreError> {
        let currency = self.same_currency(other)?;
        let amount = self
            .amount
            .checked_sub(other.amount)
            .ok_or(CoreError::Overflow)?;
        Ok(Self::new(amount, currency))
    }

    /// The amount times a factor such as a rate.
    pub fn checked_scale(self, factor: Decimal) -> Result<Self, CoreError> {
        let amount = self.amount.checked_mul(factor).ok_or(CoreError::Overflow)?;
        Ok(Self::new(amount, self.currency))
    }

    /// Rounded half away from zero to the currency's minor unit: only amounts
    /// that are booked or claimed are rounded, so rounding never compounds
    /// through a calculation.
    #[must_use]
    pub fn round_for_booking(self) -> Self {
        let amount = self.amount.round_dp_with_strategy(
            self.currency.minor_units(),
            RoundingStrategy::MidpointAwayFromZero,
        );
        Self::new(amount, self.currency)
    }

    fn same_currency(self, other: Self) -> Result<Currency, CoreError> {
        if self.currency == other.currency {
            Ok(self.currency)
        } else {
            Err(CoreError::CurrencyMismatch {
                left: self.currency,
                right: other.currency,
            })
        }
    }
}

impl Neg for Money {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.amount, self.currency)
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.amount, self.currency)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;
    use crate::{CoreError, Currency};

    fn eur() -> Result<Currency> {
        Ok(Currency::from_code("EUR")?)
    }

    fn dec(text: &str) -> Result<Decimal> {
        Ok(text.parse()?)
    }

    #[test]
    fn test_money_new_keeps_amount_and_currency() -> Result<()> {
        let money = Money::new(dec("12.345")?, eur()?);
        assert_eq!(money.amount(), dec("12.345")?);
        assert_eq!(money.currency(), eur()?);
        Ok(())
    }

    #[test]
    fn test_money_zero_is_zero() -> Result<()> {
        assert!(Money::zero(eur()?).is_zero());
        assert!(!Money::new(Decimal::ONE, eur()?).is_zero());
        Ok(())
    }

    #[test]
    fn test_money_checked_add_sums_same_currency() -> Result<()> {
        let sum = Money::new(dec("1.10")?, eur()?).checked_add(Money::new(dec("2.20")?, eur()?))?;
        assert_eq!(sum, Money::new(dec("3.30")?, eur()?));
        Ok(())
    }

    #[test]
    fn test_money_checked_add_rejects_currency_mismatch() -> Result<()> {
        let usd = Currency::from_code("USD")?;
        match Money::new(Decimal::ONE, eur()?).checked_add(Money::new(Decimal::ONE, usd)) {
            Err(CoreError::CurrencyMismatch { left, right }) => {
                assert_eq!((left, right), (eur()?, usd));
            }
            other => bail!("expected CurrencyMismatch, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_money_checked_add_reports_overflow() -> Result<()> {
        let max = Money::new(Decimal::MAX, eur()?);
        assert_eq!(max.checked_add(max), Err(CoreError::Overflow));
        Ok(())
    }

    #[test]
    fn test_money_checked_sub_subtracts_same_currency() -> Result<()> {
        let difference =
            Money::new(dec("5.00")?, eur()?).checked_sub(Money::new(dec("7.25")?, eur()?))?;
        assert_eq!(difference, Money::new(dec("-2.25")?, eur()?));
        Ok(())
    }

    #[test]
    fn test_money_checked_sub_rejects_currency_mismatch() -> Result<()> {
        let chf = Currency::from_code("CHF")?;
        let result = Money::new(Decimal::ONE, eur()?).checked_sub(Money::new(Decimal::ONE, chf));
        assert!(matches!(result, Err(CoreError::CurrencyMismatch { .. })));
        Ok(())
    }

    #[test]
    fn test_money_checked_scale_multiplies_amount() -> Result<()> {
        let bonus = Money::new(dec("1000000")?, eur()?).checked_scale(dec("0.025")?)?;
        assert_eq!(bonus, Money::new(dec("25000")?, eur()?));
        Ok(())
    }

    #[test]
    fn test_money_checked_scale_reports_overflow() -> Result<()> {
        let max = Money::new(Decimal::MAX, eur()?);
        assert_eq!(max.checked_scale(Decimal::TWO), Err(CoreError::Overflow));
        Ok(())
    }

    #[test]
    fn test_money_neg_flips_sign() -> Result<()> {
        assert_eq!(
            -Money::new(dec("4.5")?, eur()?),
            Money::new(dec("-4.5")?, eur()?)
        );
        Ok(())
    }

    #[test]
    fn test_money_round_for_booking_rounds_half_away_from_zero() -> Result<()> {
        assert_eq!(
            Money::new(dec("2.345")?, eur()?).round_for_booking(),
            Money::new(dec("2.35")?, eur()?)
        );
        assert_eq!(
            Money::new(dec("-2.345")?, eur()?).round_for_booking(),
            Money::new(dec("-2.35")?, eur()?)
        );
        Ok(())
    }

    #[test]
    fn test_money_round_for_booking_uses_minor_units() -> Result<()> {
        let jpy = Currency::from_code("JPY")?;
        assert_eq!(
            Money::new(dec("1234.5")?, jpy).round_for_booking(),
            Money::new(dec("1235")?, jpy)
        );
        Ok(())
    }

    #[test]
    fn test_money_display_shows_amount_and_code() -> Result<()> {
        assert_eq!(
            Money::new(dec("1234.50")?, eur()?).to_string(),
            "1234.50 EUR"
        );
        Ok(())
    }

    /// Amounts with up to four decimals and fourteen integer digits: far inside
    /// `Decimal`'s range, so sums of three never round and the laws below hold
    /// exactly.
    fn amount() -> impl Strategy<Value = Decimal> {
        (
            -999_999_999_999_999_999_i64..=999_999_999_999_999_999,
            0_u32..=4,
        )
            .prop_map(|(mantissa, scale)| Decimal::new(mantissa, scale))
    }

    fn currency() -> impl Strategy<Value = Currency> {
        prop::sample::select(vec!["EUR", "USD", "JPY", "CHF", "ISK"])
            .prop_filter_map("known code", |code| Currency::from_code(code).ok())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_money_checked_add_is_commutative(
            a in amount(), b in amount(), currency in currency(),
        ) {
            let (a, b) = (Money::new(a, currency), Money::new(b, currency));
            prop_assert_eq!(a.checked_add(b)?, b.checked_add(a)?);
        }

        #[test]
        fn test_money_checked_add_is_associative(
            a in amount(), b in amount(), c in amount(), currency in currency(),
        ) {
            let (a, b, c) = (Money::new(a, currency), Money::new(b, currency), Money::new(c, currency));
            prop_assert_eq!(
                a.checked_add(b)?.checked_add(c)?,
                a.checked_add(b.checked_add(c)?)?
            );
        }

        #[test]
        fn test_money_checked_sub_undoes_checked_add(
            a in amount(), b in amount(), currency in currency(),
        ) {
            let (a, b) = (Money::new(a, currency), Money::new(b, currency));
            prop_assert_eq!(a.checked_add(b)?.checked_sub(b)?, a);
        }

        #[test]
        fn test_money_round_for_booking_stays_within_half_a_minor_unit(
            a in amount(), currency in currency(),
        ) {
            let money = Money::new(a, currency);
            let rounded = money.round_for_booking();
            let half_unit = Decimal::new(5, currency.minor_units() + 1);
            prop_assert!(rounded.amount().scale() <= currency.minor_units());
            prop_assert!((rounded.amount() - money.amount()).abs() <= half_unit);
            prop_assert_eq!(rounded.round_for_booking(), rounded);
        }
    }
}
