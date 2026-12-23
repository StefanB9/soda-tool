//! The saved query, adapted to another year.

use std::fmt::Write;

/// What follows the year in a quoted first day of a year.
const DATE_END: &str = "-01-01'";

/// Moves the query's dates to `year`. Only first days of a year in quotes
/// count, such as '2026-01-01'; the earliest one becomes `year` and the
/// others keep their distance. `None` if there is no such date.
pub fn for_year(query: &str, year: u16) -> Option<String> {
    let dates: Vec<(usize, u16)> = query
        .match_indices(DATE_END)
        .filter_map(|(end, _)| {
            // The opening quote and four digits come before.
            let start = end.checked_sub(5)?;
            let digits = query.get(start..end)?.strip_prefix('\'')?;
            let is_year = digits.bytes().all(|b| b.is_ascii_digit());
            Some((start + 1, is_year.then(|| digits.parse().ok())??))
        })
        .collect();
    let first = dates.iter().map(|(_, year)| *year).min()?;
    let mut moved = String::with_capacity(query.len());
    let mut copied = 0;
    for (start, old) in dates {
        moved.push_str(&query[copied..start]);
        write!(moved, "{:04}", year.checked_add(old - first)?).ok()?;
        copied = start + 4;
    }
    moved.push_str(&query[copied..]);
    Some(moved)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn test_for_year_moves_both_ends_of_the_period() {
        let query = |from: u16, to: u16| {
            format!("SELECT 1 WHERE d >= DATE '{from}-01-01'\n AND d < DATE '{to}-01-01' -- ü")
        };
        assert_eq!(for_year(&query(2026, 2027), 2028), Some(query(2028, 2029)));
        assert_eq!(for_year(&query(2026, 2027), 2026), Some(query(2026, 2027)));
    }

    #[test]
    fn test_for_year_leaves_other_dates_alone() {
        assert_eq!(for_year("d > '2026-07-01' OR n = 2026-01-01", 2027), None);
        assert_eq!(
            for_year("a = '2026-01-01' AND b = '2026-07-01'", 2027),
            Some("a = '2027-01-01' AND b = '2026-07-01'".to_owned())
        );
        assert_eq!(for_year("", 2027), None);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_for_year_accepts_any_text(text in "['0-9ü-]{0,30}", year in 2000_u16..2100) {
            if let Some(moved) = for_year(&text, year) {
                let first = format!("'{year}-01-01'");
                prop_assert!(moved.contains(&first));
            }
        }
    }
}
