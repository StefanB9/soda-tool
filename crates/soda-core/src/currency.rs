//! ISO 4217 currencies the engine can calculate and convert in.

use std::fmt;

use crate::CoreError;

/// Supported codes with their ISO 4217 minor units.
///
/// The euro plus every currency the ECB publishes a reference rate for: amounts
/// in any other currency could never be converted for booking, so the engine
/// rejects them up front.
const KNOWN: [(&str, u8); 30] = [
    ("EUR", 2),
    ("AUD", 2),
    ("BRL", 2),
    ("CAD", 2),
    ("CHF", 2),
    ("CNY", 2),
    ("CZK", 2),
    ("DKK", 2),
    ("GBP", 2),
    ("HKD", 2),
    ("HUF", 2),
    ("IDR", 2),
    ("ILS", 2),
    ("INR", 2),
    ("ISK", 0),
    ("JPY", 0),
    ("KRW", 0),
    ("MXN", 2),
    ("MYR", 2),
    ("NOK", 2),
    ("NZD", 2),
    ("PHP", 2),
    ("PLN", 2),
    ("RON", 2),
    ("SEK", 2),
    ("SGD", 2),
    ("THB", 2),
    ("TRY", 2),
    ("USD", 2),
    ("ZAR", 2),
];

/// A supported ISO 4217 currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Currency {
    code: &'static str,
    minor_units: u8,
}

impl Currency {
    /// Looks up an upper-case ISO 4217 code such as `"EUR"`.
    pub fn from_code(code: &str) -> Result<Self, CoreError> {
        KNOWN
            .iter()
            .find(|(known, _)| *known == code)
            .map(|&(code, minor_units)| Self { code, minor_units })
            .ok_or_else(|| CoreError::UnknownCurrency(code.to_owned()))
    }

    /// The three-letter code.
    pub fn code(self) -> &'static str {
        self.code
    }

    /// Decimal places of the currency's smallest unit (2 for EUR, 0 for JPY).
    pub fn minor_units(self) -> u32 {
        u32::from(self.minor_units)
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;

    use super::*;
    use crate::CoreError;

    #[test]
    fn test_currency_from_code_accepts_eur() -> Result<()> {
        let eur = Currency::from_code("EUR")?;
        assert_eq!(eur.code(), "EUR");
        assert_eq!(eur.minor_units(), 2);
        Ok(())
    }

    #[test]
    fn test_currency_from_code_knows_zero_decimal_currencies() -> Result<()> {
        assert_eq!(Currency::from_code("JPY")?.minor_units(), 0);
        assert_eq!(Currency::from_code("ISK")?.minor_units(), 0);
        assert_eq!(Currency::from_code("KRW")?.minor_units(), 0);
        Ok(())
    }

    #[test]
    fn test_currency_from_code_rejects_unknown_code() -> Result<()> {
        match Currency::from_code("XYZ") {
            Err(CoreError::UnknownCurrency(code)) => assert_eq!(code, "XYZ"),
            other => bail!("expected UnknownCurrency, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_currency_from_code_rejects_lowercase() {
        assert!(Currency::from_code("eur").is_err());
    }

    #[test]
    fn test_currency_display_is_its_code() -> Result<()> {
        assert_eq!(Currency::from_code("CHF")?.to_string(), "CHF");
        Ok(())
    }

    #[test]
    fn test_currency_equality_follows_code() -> Result<()> {
        assert_eq!(Currency::from_code("USD")?, Currency::from_code("USD")?);
        assert_ne!(Currency::from_code("USD")?, Currency::from_code("EUR")?);
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_currency_from_code_round_trips_every_known_code(
            index in 0..KNOWN.len(),
        ) {
            let (code, minor_units) = KNOWN[index];
            let currency = Currency::from_code(code)?;
            prop_assert_eq!(currency.code(), code);
            prop_assert_eq!(currency.minor_units(), u32::from(minor_units));
        }

        #[test]
        fn test_currency_from_code_accepts_only_known_codes(code in "\\PC{0,5}") {
            let known = KNOWN.iter().any(|(known, _)| *known == code);
            prop_assert_eq!(Currency::from_code(&code).is_ok(), known);
        }
    }
}
