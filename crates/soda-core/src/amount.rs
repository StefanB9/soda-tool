//! Formulas that hold an amount from the query: the only ones the app may
//! replace.

use rust_decimal::Decimal;

use crate::address::is_three_cells;

/// A formula of the form `<amount>*<rest>`, in one of two known shapes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AmountFormula {
    /// `<amount>*AVERAGE(<sheet>!<three cells>)`: converted with a quarter's
    /// monthly rates.
    Converted {
        /// The amount.
        amount: Decimal,
        /// The cells with the rates, as written.
        rates: String,
        /// The whole formula, as written.
        text: String,
    },
    /// `<amount>*(<share>)`: the part of the amount that belongs to one
    /// currency.
    Split {
        /// The amount.
        amount: Decimal,
        /// The share with its brackets, as written.
        share: String,
        /// The whole formula, as written.
        text: String,
    },
}

impl AmountFormula {
    /// Reads a formula without its leading "="; `None` for any other form.
    pub fn parse(text: &str) -> Option<Self> {
        let (amount, rest) = text.split_once('*')?;
        // Excel writes such numbers without a plus sign or an exponent.
        let digits = amount.strip_prefix('-').unwrap_or(amount);
        if !digits.starts_with(|c: char| c.is_ascii_digit())
            || !digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            return None;
        }
        let amount = amount.parse().ok()?;
        let text = text.to_owned();
        let rates = rest
            .strip_prefix("AVERAGE(")
            .and_then(|rest| rest.strip_suffix(')'));
        if let Some(rates) = rates {
            return is_three_cells(rates).then(|| Self::Converted {
                amount,
                rates: rates.to_owned(),
                text,
            });
        }
        is_one_bracket(rest).then(|| Self::Split {
            amount,
            share: rest.to_owned(),
            text,
        })
    }

    /// The formula that converts `amount` with the rates in `rates`.
    pub fn converted(amount: Decimal, rates: &str) -> String {
        format!("{}*AVERAGE({rates})", amount.normalize())
    }

    /// The formula that takes the same share of another amount.
    pub fn with_share(amount: Decimal, share: &str) -> String {
        format!("{}*{share}", amount.normalize())
    }

    /// The amount from the query.
    pub fn amount(&self) -> Decimal {
        match self {
            Self::Converted { amount, .. } | Self::Split { amount, .. } => *amount,
        }
    }

    /// The formula as written.
    pub fn text(&self) -> &str {
        match self {
            Self::Converted { text, .. } | Self::Split { text, .. } => text,
        }
    }
}

/// True if the first bracket closes at the very end and holds something.
fn is_one_bracket(text: &str) -> bool {
    let mut depth = 0_usize;
    let mut quoted = false;
    if !text.starts_with('(') || text.len() < 3 {
        return false;
    }
    for (index, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return index + 1 == text.len();
                }
            }
            _ => {}
        }
    }
    false
}

/// An amount with two decimals and thousands separators.
pub fn amount_text(value: Decimal) -> String {
    let plain = format!("{:.2}", value.round_dp(2).abs());
    let (whole, decimals) = plain.split_once('.').unwrap_or((&plain, "00"));
    let mut text = String::with_capacity(plain.len() + whole.len() / 3 + 1);
    if value.round_dp(2) < Decimal::ZERO {
        text.push('-');
    }
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text.push('.');
    text.push_str(decimals);
    text
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn test_parse_reads_a_conversion() -> Result<()> {
        for text in [
            "1234.50*AVERAGE(Info!$T$4:$V$4)",
            "1234.50*AVERAGE(Info!T4:V4)",
            "1234.50*AVERAGE('My rates'!$T$4:$V$4)",
        ] {
            let formula = AmountFormula::parse(text).context(text)?;
            assert!(matches!(formula, AmountFormula::Converted { .. }), "{text}");
            assert_eq!(formula.amount(), "1234.50".parse()?);
            assert_eq!(formula.text(), text);
        }
        Ok(())
    }

    #[test]
    fn test_parse_reads_a_split_total() -> Result<()> {
        let share = "(J2/AVERAGE(Info!$T$5:$V$5)/(J2/AVERAGE(Info!$T$5:$V$5)+J3))";
        let text = format!("2345.60*{share}");
        let formula = AmountFormula::parse(&text).context("not read")?;
        assert!(matches!(&formula, AmountFormula::Split { share: s, .. } if s == share));
        assert_eq!(
            AmountFormula::with_share("5.50".parse()?, share),
            format!("5.5*{share}")
        );
        Ok(())
    }

    #[test]
    fn test_parse_rejects_every_other_formula() {
        for text in [
            "",
            "5",
            "5*2",
            "A1*AVERAGE(Info!$T$4:$V$4)",
            "5*AVERAGE(Info!$T$4:$V$4)+1",
            "5*AVERAGE(Info!$T$4:$V$4)*AVERAGE(Info!$T$4:$V$4)",
            "5*AVERAGE(Info!$T$4:$V$5)",
            "5*AVERAGE(Info!$T$4:$Y$4)",
            "5*AVERAGE(Info!$T$4)",
            "5*AVERAGE($T$4:$V$4)",
            "5*AVERAGE(Info!$T$4:$V$4,1)",
            "5*(A1)+(A2)",
            "5*(A1",
            "5*()",
            "5*(\")\"&A1)+(1)",
            "5*SUM(A1:A3)",
            "1E5*(A1)",
            "+5*(A1)",
        ] {
            assert_eq!(AmountFormula::parse(text), None, "{text}");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_parse_reads_back_what_is_written(
            cents in -1_000_000_000_i64..1_000_000_000,
            column in 0_u8..24,
            row in 1_u32..99,
        ) {
            let amount = Decimal::new(cents, 2);
            let (first, last) = (char::from(b'A' + column), char::from(b'A' + column + 2));
            let rates = format!("Info!${first}${row}:${last}${row}");
            let text = AmountFormula::converted(amount, &rates);
            let parsed = AmountFormula::parse(&text);
            prop_assert_eq!(parsed, Some(AmountFormula::Converted { amount, rates, text }));
        }

        #[test]
        fn test_parse_never_fails_on_any_text(text in "[0-9.*()A-C!:$\"' ]{0,24}") {
            if let Some(formula) = AmountFormula::parse(&text) {
                prop_assert_eq!(formula.text(), text);
            }
        }
    }

    #[test]
    fn test_amount_text_groups_thousands() {
        assert_eq!(amount_text(Decimal::new(12_345_675, 1)), "1,234,567.50");
        assert_eq!(amount_text(Decimal::new(-1, 3)), "0.00");
    }
}
