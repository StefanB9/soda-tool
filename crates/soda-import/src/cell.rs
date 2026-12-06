//! One cell of a sheet and how its content is read as text, number or date.

use std::str::FromStr;

use jiff::{ToSpan, civil::Date};
use rust_decimal::Decimal;

/// A cell's content as the workbook stores it.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    /// Nothing.
    Empty,
    /// Text, untrimmed.
    Text(String),
    /// A number, including dates as Excel serial numbers.
    Number(f64),
    /// A boolean.
    Bool(bool),
    /// An Excel error such as `#N/A`.
    Error(String),
}

/// Why a cell's content is not what its column needs.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CellProblem {
    /// The cell is empty but the column requires a value.
    #[error("a value is required")]
    Missing,
    /// The content is not a number.
    #[error("not a number: {0:?}")]
    NotANumber(String),
    /// A single separator before three digits could be a decimal point or a
    /// thousands separator.
    #[error("ambiguous number {0:?}: write 1.234,0 or 1,234.0")]
    AmbiguousNumber(String),
    /// The content is not a date.
    #[error("not a date: {0:?}")]
    NotADate(String),
    /// The content fails a check of its column.
    #[error("{0}")]
    Invalid(String),
}

impl Cell {
    /// The content as trimmed text; `None` when blank. Whole numbers render
    /// without a fraction, so numeric vendor numbers read as `"200004"`.
    pub fn text(&self) -> Option<String> {
        let text = match self {
            Self::Empty => return None,
            Self::Text(text) => text.trim().to_owned(),
            Self::Number(number) => number.to_string(),
            Self::Bool(value) => if *value { "TRUE" } else { "FALSE" }.to_owned(),
            Self::Error(error) => error.clone(),
        };
        (!text.is_empty()).then_some(text)
    }

    /// The content as a number; `None` when blank. Numeric cells read as the
    /// shortest decimal that round-trips, which is what Excel shows; text may
    /// use German or English separators.
    pub fn decimal(&self) -> Result<Option<Decimal>, CellProblem> {
        match self {
            Self::Number(number) => excel_decimal(*number)
                .map(Some)
                .ok_or_else(|| CellProblem::NotANumber(number.to_string())),
            Self::Text(text) if text.trim().is_empty() => Ok(None),
            Self::Text(text) => parse_number(text.trim()).map(Some),
            Self::Empty => Ok(None),
            Self::Bool(_) | Self::Error(_) => {
                Err(CellProblem::NotANumber(self.text().unwrap_or_default()))
            }
        }
    }

    /// The content as a date; `None` when blank. Numbers are Excel serials
    /// (1900 date system); text is `DD.MM.YYYY` or `YYYY-MM-DD`.
    pub fn date(&self) -> Result<Option<Date>, CellProblem> {
        let not_a_date = || CellProblem::NotADate(self.text().unwrap_or_default());
        match self {
            Self::Empty => Ok(None),
            Self::Text(text) if text.trim().is_empty() => Ok(None),
            Self::Number(serial) => excel_serial(*serial).map(Some).ok_or_else(not_a_date),
            Self::Text(text) => parse_date(text.trim()).map(Some).ok_or_else(not_a_date),
            Self::Bool(_) | Self::Error(_) => Err(not_a_date()),
        }
    }
}

/// A double as Excel shows it: rounded to fifteen significant digits, so a
/// formula result stored as `-4120.0099999999993` reads as `-4120.01`.
fn excel_decimal(number: f64) -> Option<Decimal> {
    if !number.is_finite() {
        return None;
    }
    let scientific = format!("{number:.14e}");
    let (mantissa, exponent) = scientific.split_once('e')?;
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    Decimal::from_scientific(&format!("{mantissa}e{exponent}"))
        .ok()
        .map(|value| value.normalize())
}

/// Reads `1.234,56`, `1,234.56`, `12,5` or `2.5`. With both separators the
/// last is the decimal mark; a lone separator is a decimal mark unless it could
/// as well group thousands.
pub(crate) fn parse_number(text: &str) -> Result<Decimal, CellProblem> {
    let not_a_number = || CellProblem::NotANumber(text.to_owned());
    let (sign, digits) = text
        .strip_prefix('-')
        .map_or(("", text), |rest| ("-", rest));
    if digits.is_empty()
        || !digits
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b',')
    {
        return Err(not_a_number());
    }
    let (integer, fraction) = match (digits.rfind('.'), digits.rfind(',')) {
        (Some(dot), Some(comma)) => {
            let mark = dot.max(comma);
            let group = if mark == dot { ',' } else { '.' };
            let (integer, fraction) = (&digits[..mark], &digits[mark + 1..]);
            if fraction.contains(['.', ',']) {
                return Err(not_a_number());
            }
            (ungroup(integer, group).ok_or_else(not_a_number)?, fraction)
        }
        (Some(_), None) => split_single(digits, '.', text)?,
        (None, Some(_)) => split_single(digits, ',', text)?,
        (None, None) => (digits.to_owned(), ""),
    };
    let fraction = if fraction.is_empty() {
        String::new()
    } else {
        format!(".{fraction}")
    };
    Decimal::from_str(&format!("{sign}{integer}{fraction}")).map_err(|_| not_a_number())
}

/// Splits on a text's only separator kind: once is a decimal mark, several
/// group thousands; once before exactly three digits is ambiguous.
fn split_single<'a>(
    digits: &'a str,
    separator: char,
    text: &str,
) -> Result<(String, &'a str), CellProblem> {
    let parts: Vec<&str> = digits.split(separator).collect();
    match parts.as_slice() {
        [integer, fraction] if fraction.len() == 3 && (1..=3).contains(&integer.len()) => {
            Err(CellProblem::AmbiguousNumber(text.to_owned()))
        }
        [integer, fraction] if !integer.is_empty() && !fraction.is_empty() => {
            Ok(((*integer).to_owned(), fraction))
        }
        _ => ungroup(digits, separator)
            .map(|integer| (integer, ""))
            .ok_or_else(|| CellProblem::NotANumber(text.to_owned())),
    }
}

/// Removes thousands separators, checking the groups are of three digits.
fn ungroup(integer: &str, separator: char) -> Option<String> {
    let mut groups = integer.split(separator);
    let first = groups.next()?;
    if first.is_empty() || first.len() > 3 && integer.contains(separator) {
        return None;
    }
    let mut out = String::with_capacity(integer.len());
    out.push_str(first);
    for group in groups {
        if group.len() != 3 {
            return None;
        }
        out.push_str(group);
    }
    Some(out)
}

/// An Excel serial in the 1900 date system. Serial 60 is Excel's fictitious
/// 29 February 1900, so serials from 61 on count from 30 December 1899.
fn excel_serial(serial: f64) -> Option<Date> {
    if !serial.is_finite() || serial < 1.0 || serial >= 2_958_466.0 {
        return None;
    }
    // SAFETY: the range check above keeps the truncated value within i32.
    #[expect(clippy::cast_possible_truncation, reason = "range checked above")]
    let days = serial.trunc() as i32;
    let (epoch, offset) = if days >= 61 {
        (Date::new(1899, 12, 30).ok()?, days)
    } else {
        (Date::new(1899, 12, 31).ok()?, days)
    };
    epoch.checked_add(offset.days()).ok()
}

fn parse_date(text: &str) -> Option<Date> {
    if let Some((day, rest)) = text.split_once('.') {
        let (month, year) = rest.split_once('.')?;
        return Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok();
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use jiff::civil::Date;
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;

    fn dec(text: &str) -> Result<Decimal> {
        Ok(text.parse()?)
    }

    fn text(value: &str) -> Cell {
        Cell::Text(value.to_owned())
    }

    #[test]
    fn test_cell_text_trims_and_skips_blank() {
        assert_eq!(text("  Acme ").text(), Some("Acme".to_owned()));
        assert_eq!(text("   ").text(), None);
        assert_eq!(Cell::Empty.text(), None);
    }

    #[test]
    fn test_cell_text_renders_whole_numbers_without_fraction() {
        assert_eq!(Cell::Number(200_004.0).text(), Some("200004".to_owned()));
        assert_eq!(Cell::Number(2.5).text(), Some("2.5".to_owned()));
    }

    #[test]
    fn test_cell_decimal_reads_numbers_exactly_as_shown() -> Result<()> {
        assert_eq!(Cell::Number(200_568.4).decimal()?, Some(dec("200568.4")?));
        assert_eq!(Cell::Number(0.1).decimal()?, Some(dec("0.1")?));
        assert_eq!(Cell::Number(-857.7).decimal()?, Some(dec("-857.7")?));
        assert_eq!(Cell::Empty.decimal()?, None);
        Ok(())
    }

    #[test]
    fn test_cell_decimal_keeps_excel_precision_of_fifteen_digits() -> Result<()> {
        // A formula result Excel shows as -4120.01.
        assert_eq!(
            Cell::Number(-(4_120.0 + 0.009_999_999_999)).decimal()?,
            Some(dec("-4120.01")?)
        );
        assert_eq!(Cell::Number(0.1 + 0.2).decimal()?, Some(dec("0.3")?));
        assert_eq!(
            Cell::Number(123_456_789_012_345.0).decimal()?,
            Some(dec("123456789012345")?)
        );
        assert_eq!(
            Cell::Number(1e-20).decimal()?,
            Some(dec("0.00000000000000000001")?)
        );
        Ok(())
    }

    #[test]
    fn test_cell_decimal_reads_german_and_english_text() -> Result<()> {
        for (shown, value) in [
            ("1.234,56", "1234.56"),
            ("1,234.56", "1234.56"),
            ("-1.234.567,8", "-1234567.8"),
            ("12,5", "12.5"),
            ("2.5", "2.5"),
            ("1234", "1234"),
            (" 7 ", "7"),
            ("6,900,298.55", "6900298.55"),
        ] {
            assert_eq!(text(shown).decimal()?, Some(dec(value)?), "{shown}");
        }
        Ok(())
    }

    #[test]
    fn test_cell_decimal_rejects_ambiguous_thousands() {
        for shown in ["1.234", "12,345", "-999.000"] {
            assert_eq!(
                text(shown).decimal(),
                Err(CellProblem::AmbiguousNumber(shown.trim().to_owned())),
                "{shown}"
            );
        }
    }

    #[test]
    fn test_cell_decimal_rejects_non_numbers() {
        for shown in ["abc", "1,2,3.4.5", "1.2.3", "--1", "1 000", "#N/A"] {
            assert_eq!(
                text(shown).decimal(),
                Err(CellProblem::NotANumber(shown.to_owned())),
                "{shown}"
            );
        }
        assert_eq!(
            Cell::Error("#DIV/0!".to_owned()).decimal(),
            Err(CellProblem::NotANumber("#DIV/0!".to_owned()))
        );
        assert_eq!(
            Cell::Bool(true).decimal(),
            Err(CellProblem::NotANumber("TRUE".to_owned()))
        );
    }

    #[test]
    fn test_cell_date_reads_excel_serials() -> Result<()> {
        assert_eq!(Cell::Number(46_023.0).date()?, Some(Date::new(2026, 1, 1)?));
        assert_eq!(Cell::Number(61.0).date()?, Some(Date::new(1900, 3, 1)?));
        assert_eq!(Cell::Number(1.0).date()?, Some(Date::new(1900, 1, 1)?));
        assert_eq!(Cell::Empty.date()?, None);
        Ok(())
    }

    #[test]
    fn test_cell_date_reads_german_and_iso_text() -> Result<()> {
        assert_eq!(text("31.12.2026").date()?, Some(Date::new(2026, 12, 31)?));
        assert_eq!(text("2026-12-31").date()?, Some(Date::new(2026, 12, 31)?));
        Ok(())
    }

    #[test]
    fn test_cell_date_rejects_other_content() {
        for cell in [text("31/12/2026"), text("32.12.2026"), Cell::Number(0.0)] {
            assert!(
                matches!(cell.date(), Err(CellProblem::NotADate(_))),
                "{cell:?}"
            );
        }
    }

    #[test]
    fn test_cell_problem_display() {
        assert_eq!(CellProblem::Missing.to_string(), "a value is required");
        assert_eq!(
            CellProblem::NotANumber("x".to_owned()).to_string(),
            "not a number: \"x\""
        );
        assert_eq!(
            CellProblem::AmbiguousNumber("1.234".to_owned()).to_string(),
            "ambiguous number \"1.234\": write 1.234,0 or 1,234.0"
        );
        assert_eq!(
            CellProblem::NotADate("x".to_owned()).to_string(),
            "not a date: \"x\""
        );
        assert_eq!(CellProblem::Invalid("bad".to_owned()).to_string(), "bad");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_cell_decimal_reads_both_text_formats_alike(
            units in 0_i64..1_000_000_000,
            cents in 0_i64..100,
            negative in any::<bool>(),
        ) {
            let value = Decimal::new(units * 100 + cents, 2) * if negative { Decimal::NEGATIVE_ONE } else { Decimal::ONE };
            let sign = if negative && !value.is_zero() { "-" } else { "" };
            let grouped = |separator: char| {
                let digits = units.to_string();
                let mut out = String::with_capacity(digits.len() * 2);
                for (index, digit) in digits.chars().enumerate() {
                    if index > 0 && (digits.len() - index) % 3 == 0 {
                        out.push(separator);
                    }
                    out.push(digit);
                }
                out
            };
            let german = format!("{sign}{},{cents:02}", grouped('.'));
            let english = format!("{sign}{}.{cents:02}", grouped(','));
            prop_assert_eq!(text(&german).decimal(), Ok(Some(value)));
            prop_assert_eq!(text(&english).decimal(), Ok(Some(value)));
        }

        #[test]
        fn test_cell_decimal_round_trips_numeric_cells(mantissa in -99_999_999_999_999_i64..99_999_999_999_999, scale in 0_u32..=4) {
            let value = Decimal::new(mantissa, scale);
            let float: f64 = value.to_string().parse().map_err(|_| TestCaseError::fail("float"))?;
            prop_assert_eq!(Cell::Number(float).decimal(), Ok(Some(value.normalize())));
        }
    }
}
