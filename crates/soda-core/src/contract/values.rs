//! Reads the figures of a contract, in English and in German.

use rust_decimal::{Decimal, prelude::ToPrimitive};

use crate::{
    calculate::{Invoicing, Unit},
    calendar,
    check::EXCEL_TO_1970,
};

/// Reads a share, such as "2.15%" or "2,15 %".
pub(crate) fn share(text: &str) -> Option<Decimal> {
    let number = text.trim().strip_suffix('%')?.trim().replace(',', ".");
    if !number.starts_with(|first: char| first.is_ascii_digit()) {
        return None;
    }
    let percent: Decimal = number.parse().ok()?;
    Some((percent / Decimal::ONE_HUNDRED).normalize())
}

/// Reads an amount, such as "80,000", "80.000,50" or "EUR 2,500".
pub(crate) fn amount(text: &str) -> Option<Decimal> {
    let number = text
        .trim()
        .trim_start_matches(|c: char| c == '€' || c.is_ascii_uppercase())
        .trim_end_matches(|c: char| c == '€' || c.is_ascii_uppercase())
        .trim();
    let mut parts: Vec<&str> = number.split([',', '.']).collect();
    let digits = |part: &&str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if !parts.iter().all(digits) {
        return None;
    }
    // Three digits after the last separator are thousands in both languages.
    let fraction = match parts.as_slice() {
        [_, .., last] if last.len() < 3 => parts.pop(),
        _ => None,
    };
    let (first, thousands) = parts.split_first()?;
    let grouped = thousands.iter().all(|part| part.len() == 3);
    let fits = grouped && (thousands.is_empty() || first.len() <= 3);
    if !fits {
        return None;
    }
    let whole = parts.concat();
    fraction.map_or_else(
        || whole.parse().ok(),
        |fraction| format!("{whole}.{fraction}").parse().ok(),
    )
}

/// Where a level starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bound {
    /// Everything below the first level.
    Below,
    /// From a value on.
    From(Decimal, Unit),
}

/// Reads a level, such as "< 10 %" or ">= 1,000,000".
pub(super) fn bound(text: &str) -> Option<Bound> {
    let value = |rest: &str| {
        let share = share(rest).map(|share| (share, Unit::Percent));
        // A dot can stand behind the number, such as "1,000,000. EUR".
        let number = |c: char| c == '.' || c == '€' || c == ' ' || c.is_ascii_uppercase();
        share.or_else(|| Some((amount(rest.trim_end_matches(number))?, Unit::Amount)))
    };
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('<') {
        return value(rest).map(|_| Bound::Below);
    }
    let rest = text.strip_prefix('>').or_else(|| text.strip_prefix('≥'))?;
    let (from, unit) = value(rest.trim_start_matches('='))?;
    Some(Bound::From(from, unit))
}

/// Reads when something is paid; `None` if the workbook has no word for it.
pub(super) fn invoicing(text: &str) -> Option<Invoicing> {
    let text = text.trim().to_lowercase();
    // Both words are used.
    let text = match text.strip_suffix("invoicing") {
        Some(when) => format!("{when}payment"),
        None => text,
    };
    match text.as_str() {
        "quarterly payment" => Some(Invoicing::Quarterly),
        "half-yearly payment" => Some(Invoicing::BiAnnually),
        "payment at year end" => Some(Invoicing::Annually),
        "one-off payment" => Some(Invoicing::OneOff(None)),
        _ => None,
    }
}

/// Splits "Bonus¹⁾⁵⁾" into its name and the numbers of its footnotes.
pub(super) fn footnotes(label: &str) -> (String, Vec<u8>) {
    let mut numbers = Vec::new();
    let name = label
        .chars()
        .filter(|c| {
            let number = match c {
                '¹' => 1,
                '²' => 2,
                '³' => 3,
                // Their last digit in Unicode is their number.
                '⁴'..='⁹' => u8::try_from(u32::from(*c) & 0xF).unwrap_or_default(),
                '⁾' => return false,
                _ => return true,
            };
            numbers.push(number);
            false
        })
        .collect::<String>();
    (name.trim().to_owned(), numbers)
}

/// The dates of a text, such as "31.12.2025".
pub(crate) fn dates(text: &str) -> Vec<u32> {
    text.split_whitespace()
        .filter_map(|word| {
            let word = word.trim_matches(|c: char| !c.is_ascii_digit());
            let mut parts = word.split('.');
            let day = parts.next()?.parse().ok()?;
            let month = parts.next()?.parse().ok()?;
            let year = parts.next()?.parse().ok()?;
            calendar::day(year, month, day).filter(|_| parts.next().is_none())
        })
        .collect()
}

/// A single day, as a date or as Excel's number.
pub(crate) fn day_of(text: &str) -> Option<u32> {
    if let [day] = dates(text).as_slice() {
        return Some(*day);
    }
    let serial: Decimal = text.trim().parse().ok()?;
    serial.trunc().to_u32()?.checked_sub(EXCEL_TO_1970)
}

/// True if a text has a percentage or an amount.
pub(super) fn has_figures(text: &str) -> bool {
    let has_digit = text.contains(|c: char| c.is_ascii_digit());
    let currency = ["€", "EUR", "GBP", "USD", "£", "$"];
    let large = |word: &str| {
        let word = word.trim_matches(|c: char| !c.is_ascii_digit());
        word.len() > 4 && dates(word).is_empty() && amount(word).is_some()
    };
    has_digit && (text.contains('%') || currency.iter().any(|sign| text.contains(sign)))
        || text.split_whitespace().any(large)
}
