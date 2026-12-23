//! Rows for a part of the year, by their description.

use std::ops::RangeInclusive;

use crate::calendar::MONTHS;

/// Splits a description such as "Dry - Jul" into the rows' common name and
/// the months. Without a period it is the whole year.
pub(super) fn split_period(description: &str) -> (String, RangeInclusive<u8>) {
    const SEPARATORS: [char; 5] = [' ', '-', '\u{2013}', ',', '/'];
    let trim = |text: &str| text.trim_end_matches(SEPARATORS).to_owned();
    let cut_word = |text: &str| -> (String, String) {
        let text = trim(text);
        let start = text.rfind(SEPARATORS).map_or(0, |at| {
            at + text[at..].chars().next().map_or(0, char::len_utf8)
        });
        (text[..start].to_owned(), text[start..].to_owned())
    };
    let (before, last) = cut_word(description);
    if let Some(months) = part_of_year(&last) {
        return (trim(&before), months);
    }
    let Some(end) = month(&last) else {
        return (description.to_owned(), 1..=12);
    };
    let (earlier, first) = cut_word(&before);
    match month(&first) {
        Some(start) if start < end => (trim(&earlier), start..=end),
        _ => (trim(&before), end..=end),
    }
}

/// Reads "Q1" to "Q4", "H1" and "H2".
fn part_of_year(word: &str) -> Option<RangeInclusive<u8>> {
    let (length, number) = match word.split_at_checked(1)? {
        ("Q", number) => (3, number),
        ("H", number) => (6, number),
        _ => return None,
    };
    let last = number.parse::<u8>().ok()?.checked_mul(length)?;
    (1..=12).contains(&last).then(|| last - length + 1..=last)
}

/// Reads an English month, in full or its first three letters.
fn month(word: &str) -> Option<u8> {
    (1..)
        .zip(MONTHS)
        .find(|(_, name)| {
            word.eq_ignore_ascii_case(name)
                || name
                    .get(..3)
                    .is_some_and(|short| word.eq_ignore_ascii_case(short))
        })
        .map(|(number, _)| number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_split_period_reads_months_quarters_and_halves() {
        for (description, name, months) in [
            ("Dry - Jul", "Dry", 7..=7),
            ("Dry - December", "Dry", 12..=12),
            ("Jun - Dec", "", 6..=12),
            ("Dry Jan-Mar", "Dry", 1..=3),
            ("Q3", "", 7..=9),
            ("Wet, Q1", "Wet", 1..=3),
            ("H2", "", 7..=12),
            ("Wet - Total", "Wet - Total", 1..=12),
            ("Summary", "Summary", 1..=12),
            ("Dry - Dec - Jun", "Dry - Dec", 6..=6),
            ("Q5", "Q5", 1..=12),
            ("", "", 1..=12),
        ] {
            assert_eq!(
                split_period(description),
                (name.to_owned(), months),
                "{description}"
            );
        }
    }
}
