//! Volumes, rates and growth: the non-money numbers of a condition.

use std::fmt;

use rust_decimal::Decimal;

use crate::CoreError;

/// A weight in metric tonnes. Negative for returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tonnes(Decimal);

impl Tonnes {
    /// No weight.
    pub const ZERO: Self = Self(Decimal::ZERO);

    /// A weight in tonnes.
    pub fn new(tonnes: Decimal) -> Self {
        Self(tonnes)
    }

    /// The weight in tonnes.
    pub fn value(self) -> Decimal {
        self.0
    }

    /// The sum.
    pub fn checked_add(self, other: Self) -> Result<Self, CoreError> {
        self.0
            .checked_add(other.0)
            .map(Self)
            .ok_or(CoreError::Overflow)
    }
}

impl fmt::Display for Tonnes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} t", self.0)
    }
}

/// A non-negative rate, stored as a fraction (2.5% is 0.025).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Rate(Decimal);

impl Rate {
    /// Nothing paid.
    pub const ZERO: Self = Self(Decimal::ZERO);

    /// A rate given in percent, as agreements state it.
    pub fn from_percent(percent: Decimal) -> Result<Self, CoreError> {
        if percent.is_sign_negative() && !percent.is_zero() {
            return Err(CoreError::NegativeRate(percent));
        }
        // Dividing by a hundred only shifts the scale, so it cannot overflow.
        Ok(Self(percent / Decimal::ONE_HUNDRED))
    }

    /// A rate given as a fraction, as calculations derive it.
    pub(crate) fn from_fraction(fraction: Decimal) -> Result<Self, CoreError> {
        if fraction.is_sign_negative() && !fraction.is_zero() {
            return Err(CoreError::NegativeRate(fraction * Decimal::ONE_HUNDRED));
        }
        Ok(Self(fraction))
    }

    /// The rate as a fraction, ready to multiply an amount.
    pub fn fraction(self) -> Decimal {
        self.0
    }

    /// The rate in percent.
    pub fn percent(self) -> Decimal {
        // The fraction came from a percent divided by a hundred, so this fits.
        self.0 * Decimal::ONE_HUNDRED
    }
}

impl fmt::Display for Rate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}%", self.percent().normalize())
    }
}

/// Relative change against a reference, in percent. Negative when the base
/// shrank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GrowthPct(Decimal);

impl GrowthPct {
    /// Growth of `current` over `reference`: 1.2M over 1.0M is 20%.
    pub fn between(current: Decimal, reference: Decimal) -> Result<Self, CoreError> {
        if reference.is_zero() {
            return Err(CoreError::ZeroGrowthReference);
        }
        current
            .checked_sub(reference)
            .and_then(|change| change.checked_div(reference))
            .and_then(|ratio| ratio.checked_mul(Decimal::ONE_HUNDRED))
            .map(Self)
            .ok_or(CoreError::Overflow)
    }

    /// The growth in percent.
    pub fn percent(self) -> Decimal {
        self.0
    }
}

impl fmt::Display for GrowthPct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}%", self.0.normalize())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;
    use crate::CoreError;

    fn dec(text: &str) -> Result<Decimal> {
        Ok(text.parse()?)
    }

    #[test]
    fn test_tonnes_checked_add_sums() -> Result<()> {
        let sum = Tonnes::new(dec("1.5")?).checked_add(Tonnes::new(dec("-0.25")?))?;
        assert_eq!(sum, Tonnes::new(dec("1.25")?));
        Ok(())
    }

    #[test]
    fn test_tonnes_checked_add_reports_overflow() {
        let max = Tonnes::new(Decimal::MAX);
        assert_eq!(max.checked_add(max), Err(CoreError::Overflow));
    }

    #[test]
    fn test_tonnes_display_has_unit() -> Result<()> {
        assert_eq!(Tonnes::new(dec("12.5")?).to_string(), "12.5 t");
        Ok(())
    }

    #[test]
    fn test_rate_from_percent_converts_to_fraction() -> Result<()> {
        let rate = Rate::from_percent(dec("2.5")?)?;
        assert_eq!(rate.fraction(), dec("0.025")?);
        assert_eq!(rate.percent(), dec("2.5")?);
        Ok(())
    }

    #[test]
    fn test_rate_from_percent_rejects_negative() -> Result<()> {
        match Rate::from_percent(dec("-1")?) {
            Err(CoreError::NegativeRate(percent)) => assert_eq!(percent, dec("-1")?),
            other => bail!("expected NegativeRate, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_rate_zero_is_zero_percent() {
        assert_eq!(Rate::ZERO.percent(), Decimal::ZERO);
    }

    #[test]
    fn test_rate_display_is_percent() -> Result<()> {
        assert_eq!(Rate::from_percent(dec("2.5")?)?.to_string(), "2.5%");
        Ok(())
    }

    #[test]
    fn test_growth_between_measures_relative_change() -> Result<()> {
        let growth = GrowthPct::between(dec("1200000")?, dec("1000000")?)?;
        assert_eq!(growth.percent(), dec("20")?);
        Ok(())
    }

    #[test]
    fn test_growth_between_can_be_negative() -> Result<()> {
        assert_eq!(
            GrowthPct::between(dec("90")?, dec("100")?)?.percent(),
            dec("-10")?
        );
        Ok(())
    }

    #[test]
    fn test_growth_between_rejects_zero_reference() {
        assert_eq!(
            GrowthPct::between(Decimal::ONE, Decimal::ZERO),
            Err(CoreError::ZeroGrowthReference)
        );
    }

    #[test]
    fn test_growth_display_is_percent() -> Result<()> {
        assert_eq!(
            GrowthPct::between(dec("110")?, dec("100")?)?.to_string(),
            "10%"
        );
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_rate_from_percent_round_trips(mantissa in 0_i64..=1_000_000, scale in 0_u32..=4) {
            let percent = Decimal::new(mantissa, scale);
            prop_assert_eq!(Rate::from_percent(percent)?.percent(), percent);
        }

        #[test]
        fn test_growth_between_recovers_applied_growth(
            reference in 1_i64..=1_000_000_000_000,
            growth_hundredths in -10_000_i64..=100_000,
        ) {
            // Growth with two decimals applied to a whole reference divides back exactly.
            let reference = Decimal::from(reference);
            let growth = Decimal::new(growth_hundredths, 2);
            let current = reference + reference * growth / Decimal::ONE_HUNDRED;
            prop_assert_eq!(
                GrowthPct::between(current, reference)?.percent().normalize(),
                growth.normalize()
            );
        }
    }
}
