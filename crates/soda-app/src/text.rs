//! Figures in words, as the screens show them.

use rust_decimal::Decimal;
use soda_core::{NewFigure, Quarter, date};

/// An amount with two decimals and thousands separators.
pub(crate) fn amount(value: Decimal) -> String {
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

/// An amount, or a dash if there is none.
pub(crate) fn amount_or_dash(value: Option<Decimal>) -> String {
    value.map_or_else(|| "–".to_owned(), amount)
}

/// A change in percent, always with its sign.
pub(crate) fn percent(change: Decimal) -> String {
    let sign = if change > Decimal::ZERO { "+" } else { "" };
    format!("{sign}{change:.1} %")
}

/// The header of a VAT column as Excel shows it: "8%" for 0.08.
pub(crate) fn vat_header(header: &str) -> String {
    header
        .parse::<Decimal>()
        .map_or_else(|_| header.to_owned(), share)
}

/// A share in percent: "2.25%" for 0.0225.
pub(crate) fn share(share: Decimal) -> String {
    let percent = (share.round_dp(4) * Decimal::ONE_HUNDRED).normalize();
    format!("{percent}%")
}

/// A quarter, such as "Q3 2026".
pub(crate) fn quarter(quarter: Quarter) -> String {
    format!("Q{} {}", quarter.number(), quarter.year())
}

/// What will stand in the cell.
pub(crate) fn figure(new: &NewFigure) -> String {
    match new {
        NewFigure::Number(number) => amount(*number),
        NewFigure::Formula { text, .. } => format!("={text}"),
    }
}

/// The names of months, such as "Nov, Dec".
pub(crate) fn months(months: &[u8]) -> String {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let names: Vec<&str> = months
        .iter()
        .filter_map(|month| NAMES.get(usize::from(*month).checked_sub(1)?).copied())
        .collect();
    names.join(", ")
}

/// A day counted from 1970-01-01, such as "24 Dec 2026".
pub(crate) fn day(day: u32) -> String {
    date(day).map_or_else(String::new, |(year, month, day)| {
        format!("{day} {} {year}", months(&[month]))
    })
}

/// A count with its noun: "1 cell", "2 cells".
pub(crate) fn count(count: usize, noun: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{plural}")
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;

    #[test]
    fn test_day_names_the_month() {
        assert_eq!(day(20_811), "24 Dec 2026");
    }

    #[test]
    fn test_amount_groups_thousands() -> Result<()> {
        for (value, text) in [
            ("0", "0.00"),
            ("999.999", "1,000.00"),
            ("1234567.5", "1,234,567.50"),
            ("-123456", "-123,456.00"),
            ("-0.001", "0.00"),
        ] {
            assert_eq!(amount(value.parse()?), text);
        }
        assert_eq!(amount_or_dash(None), "–");
        Ok(())
    }

    #[test]
    fn test_percent_has_a_sign() -> Result<()> {
        assert_eq!(percent("4.6".parse()?), "+4.6 %");
        assert_eq!(percent("-12".parse()?), "-12.0 %");
        assert_eq!(percent(Decimal::ZERO), "0.0 %");
        Ok(())
    }

    #[test]
    fn test_vat_header_shows_shares_in_percent() {
        for (header, text) in [
            ("0.08", "8%"),
            ("0.055", "5.5%"),
            ("0.2", "20%"),
            ("0", "0%"),
            ("0%/8%", "0%/8%"),
            ("0% Imp", "0% Imp"),
        ] {
            assert_eq!(vat_header(header), text);
        }
    }

    #[test]
    fn test_words_for_quarters_months_and_counts() -> Result<()> {
        assert_eq!(quarter(Quarter::new(2026, 3).context("Q3")?), "Q3 2026");
        assert_eq!(months(&[11, 12]), "Nov, Dec");
        assert_eq!(months(&[0, 13]), "");
        assert_eq!(count(1, "cell"), "1 cell");
        assert_eq!(count(0, "cell"), "0 cells");
        Ok(())
    }

    #[test]
    fn test_figure_shows_what_the_cell_gets() {
        assert_eq!(figure(&NewFigure::Number(1500.into())), "1,500.00");
        let formula = NewFigure::Formula {
            text: "5*AVERAGE(A1:A3)".to_owned(),
            replaces: None,
        };
        assert_eq!(figure(&formula), "=5*AVERAGE(A1:A3)");
    }
}
