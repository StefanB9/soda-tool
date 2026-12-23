//! Kinds of VAT, and which one a country's figures go to.

use rust_decimal::{Decimal, prelude::ToPrimitive};

/// How VAT applies to a purchase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum VatKind {
    /// An import, without VAT on the invoice.
    Import,
    /// Within the EU or with reverse charge: a rate, but none charged.
    NotCharged,
    /// Charged on the invoice.
    Charged,
}

/// A kind of VAT with its rate. The greater one is the worse case: the
/// higher rate, and at the same rate the one that is charged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Vat {
    /// The rate in tenths of a percent.
    rate: u16,
    kind: VatKind,
}

impl Vat {
    /// An import.
    pub const IMPORT: Self = Self {
        rate: 0,
        kind: VatKind::Import,
    };

    /// A rate in percent, charged or not.
    pub fn new(percent: Decimal, charged: bool) -> Option<Self> {
        let tenths = percent.checked_mul(Decimal::TEN)?;
        let rate = tenths.to_u16().filter(|rate| *rate <= 1000)?;
        (tenths == Decimal::from(rate)).then_some(Self {
            rate,
            kind: if charged && rate > 0 {
                VatKind::Charged
            } else {
                VatKind::NotCharged
            },
        })
    }

    /// The rate in tenths of a percent.
    pub fn rate(self) -> u16 {
        self.rate
    }

    /// How it applies.
    pub fn kind(self) -> VatKind {
        self.kind
    }

    /// Reads a column header: "0.08" is charged, "0%/8%" is not, "0% Imp"
    /// is an import.
    pub(crate) fn from_header(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.to_lowercase().contains("imp") {
            return Some(Self::IMPORT);
        }
        if let Some(rate) = text.strip_prefix("0%/") {
            return Self::new(rate.strip_suffix('%')?.parse().ok()?, false);
        }
        // Rates come from `f64` cells, so 0.07 may have a long tail.
        let share = Decimal::from_str_exact(text).ok()?.round_dp(4);
        Self::new(share.checked_mul(Decimal::ONE_HUNDRED)?, true)
    }

    /// Reads an account's name, such as "BE - intracommunity 21%".
    pub(crate) fn from_account(name: &str, charged: bool) -> Option<Self> {
        if name.to_lowercase().contains("import") {
            return Some(Self::IMPORT);
        }
        let rate = name.trim().strip_suffix('%')?;
        let start = rate
            .rfind(|digit: char| !digit.is_ascii_digit() && digit != ',')
            .map_or(0, |last| last + 1);
        Self::new(rate.get(start..)?.replace(',', ".").parse().ok()?, charged)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};
    use proptest::prelude::*;

    use super::*;

    fn vat(percent: &str, charged: bool) -> Result<Vat> {
        Vat::new(percent.parse()?, charged).context("not a rate")
    }

    #[test]
    fn test_vat_orders_by_rate_then_by_charge() -> Result<()> {
        let mut all = [
            vat("8", true)?,
            vat("21", false)?,
            Vat::IMPORT,
            vat("0", false)?,
            vat("8", false)?,
            vat("12", true)?,
        ];
        all.sort();
        assert_eq!(
            all,
            [
                Vat::IMPORT,
                vat("0", false)?,
                vat("8", false)?,
                vat("8", true)?,
                vat("12", true)?,
                vat("21", false)?,
            ]
        );
        Ok(())
    }

    #[test]
    fn test_vat_refuses_impossible_rates() -> Result<()> {
        for percent in ["-1", "101", "5.55"] {
            assert_eq!(Vat::new(percent.parse()?, true), None, "{percent}");
        }
        Ok(())
    }

    #[test]
    fn test_vat_reads_column_headers() -> Result<()> {
        for (text, expected) in [
            ("0.08", Some(vat("8", true)?)),
            ("0.22", Some(vat("22", true)?)),
            ("0%/23%", Some(vat("23", false)?)),
            ("0", Some(vat("0", false)?)),
            ("0% Imp", Some(Vat::IMPORT)),
            ("0%/xx%", None),
            ("xx%", None),
            ("", None),
        ] {
            assert_eq!(Vat::from_header(text), expected, "{text}");
        }
        Ok(())
    }

    #[test]
    fn test_vat_reads_account_names() -> Result<()> {
        for (name, charged, expected) in [
            ("BE - deductable 21%", true, Some(vat("21", true)?)),
            (
                "FR- local reverse charge 20%",
                false,
                Some(vat("20", false)?),
            ),
            ("FR - intracommunity 5,5%", false, Some(vat("5.5", false)?)),
            ("GB - domestic 0%", false, Some(vat("0", false)?)),
            ("SK - iimports", false, Some(Vat::IMPORT)),
            ("Row Labels", false, None),
        ] {
            assert_eq!(Vat::from_account(name, charged), expected, "{name}");
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_vat_round_trips_through_headers(percent in 1_u16..=100, charged: bool) {
            let header = if charged {
                Decimal::new(percent.into(), 2).to_string()
            } else {
                format!("0%/{percent}%")
            };
            let expected = Vat::new(percent.into(), charged);
            prop_assert!(expected.is_some());
            prop_assert_eq!(Vat::from_header(&header), expected);
        }
    }
}
