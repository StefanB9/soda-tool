//! Day counts as calendar dates.

/// The English names of the months.
pub(crate) const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Days from 0000-03-01 to 1970-01-01.
const TO_1970: u32 = 719_468;

/// The year, month and day of a day counted from 1970-01-01; `None` past the
/// year 9999.
pub fn date(day: u32) -> Option<(u16, u8, u8)> {
    // Years start in March here, so that a leap day ends its year.
    let days = day.checked_add(TO_1970)?;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = era * 400 + year_of_era + u32::from(month <= 2);
    if year > 9999 {
        return None;
    }
    Some((
        u16::try_from(year).ok()?,
        u8::try_from(month).ok()?,
        u8::try_from(day).ok()?,
    ))
}

/// The day of a date, counted from 1970-01-01; `None` if there is no such
/// date or it is earlier.
pub(crate) fn day(year: u16, month: u8, day: u8) -> Option<u32> {
    let (year, number) = (u32::from(year), u32::from(day));
    let shifted = u32::from(month).checked_add(9)? % 12;
    let year = year.checked_sub(u32::from(month <= 2))?;
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * shifted + 2) / 5 + number;
    // Only a real date comes back the same.
    let found = days.checked_sub(TO_1970 + 1)?;
    let (_, found_month, found_day) = date(found)?;
    ((found_month, found_day) == (month, day)).then_some(found)
}

/// A day such as "31.12.2026".
pub fn day_text(day: u32) -> String {
    date(day).map_or_else(String::new, |(year, month, day)| {
        format!("{day:02}.{month:02}.{year}")
    })
}

/// The day of a date that was typed like "31.12.2026"; `None` if it is not
/// complete or there is no such date.
pub fn typed_day(text: &str) -> Option<u32> {
    let mut parts = text.trim().split('.');
    let mut number = |digits: std::ops::RangeInclusive<usize>| {
        let part = parts.next()?;
        let is_number = part.bytes().all(|byte| byte.is_ascii_digit());
        (is_number && digits.contains(&part.len())).then_some(part)
    };
    let (own, month, year) = (number(1..=2)?, number(1..=2)?, number(4..=4)?);
    if parts.next().is_some() {
        return None;
    }
    day(year.parse().ok()?, month.parse().ok()?, own.parse().ok()?)
}

/// The last day of a month.
pub(crate) fn last_day(year: u16, month: u8) -> Option<u32> {
    (28..=31).rev().find_map(|last| day(year, month, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_date_knows_leap_years() {
        for (day, expected) in [
            (0, (1970, 1, 1)),
            (11_016, (2000, 2, 29)),
            (11_017, (2000, 3, 1)),
            (19_782, (2024, 2, 29)),
            (20_819, (2027, 1, 1)),
        ] {
            assert_eq!(date(day), Some(expected), "{day}");
        }
        assert_eq!(date(u32::MAX), None);
    }

    #[test]
    fn test_typed_day_needs_a_complete_date() {
        for (text, expected) in [
            ("30.09.2026", day(2026, 9, 30)),
            (" 1.2.2027 ", day(2027, 2, 1)),
            ("31.09.2026", None),
            ("30.09.26", None),
            ("30.09.202", None),
            ("30.09.", None),
            ("30.09.2026.", None),
            ("+1.09.2026", None),
            ("", None),
        ] {
            assert_eq!(typed_day(text), expected, "{text}");
        }
    }

    #[test]
    fn test_day_finds_only_real_dates() {
        for expected in (0..60_000).step_by(17).chain([11_016, 11_017]) {
            let found = date(expected).and_then(|(year, month, number)| day(year, month, number));
            assert_eq!(found, Some(expected));
        }
        for (year, month, number) in [
            (2026, 2, 29),
            (2026, 4, 31),
            (2026, 0, 1),
            (2026, 13, 1),
            (2026, 1, 0),
            (1969, 12, 31),
            (0, 1, 1),
        ] {
            assert_eq!(day(year, month, number), None, "{year}-{month}-{number}");
        }
        assert_eq!(last_day(2024, 2), day(2024, 2, 29));
        assert_eq!(last_day(2026, 13), None);
    }
}
