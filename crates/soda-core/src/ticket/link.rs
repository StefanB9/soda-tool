//! Where the ticket system shows a ticket.

use crate::{
    check::head_row,
    headers::Headers,
    layout::{Formula, Grid, text},
    ticket::ticket_number,
};

/// The address of the ticket system, as the workbook's own links have it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TicketLinks {
    /// What comes before a ticket's key; `None` if the workbook has no links.
    base: Option<String>,
}

impl TicketLinks {
    /// The address of a ticket; `None` for a text that is no ticket.
    pub fn url(&self, key: &str) -> Option<String> {
        let (base, key) = (self.base.as_ref()?, key.trim());
        let is_plain = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_');
        (ticket_number(key).is_some() && key.chars().all(is_plain)).then(|| format!("{base}{key}"))
    }
}

/// The address before the key in `HYPERLINK("https://…/"&"ABC-1","ABC-1")` or
/// `HYPERLINK("https://…/ABC-1","ABC-1")`.
fn base<'a>(formula: &'a str, key: &str) -> Option<&'a str> {
    let address = formula.trim().strip_prefix("HYPERLINK(\"")?;
    let (address, _) = address.split_once('"')?;
    let base = address.strip_suffix(key).unwrap_or(address);
    (base.starts_with("https://") && base.ends_with(['/', '='])).then_some(base)
}

/// Finds the address in the links of the conditions' tickets. The lowest one
/// counts: new rows have the current address.
pub fn read_ticket_links(conditions: &impl Grid) -> TicketLinks {
    let find = || {
        let head = head_row(conditions).ok()?;
        let column = Headers::read(conditions, head).find("Link to CCH")?;
        (head + 1..=conditions.size().0).rev().find_map(|row| {
            let Some(Formula::Own(formula)) = conditions.content(row, column).formula else {
                return None;
            };
            base(&formula, &text(conditions, row, column)).map(str::to_owned)
        })
    };
    TicketLinks { base: find() }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::layout::{Content, Value, test_support::Cells};

    /// The conditions with these formulas in the tickets' column.
    fn links(formulas: &[(&str, &str)]) -> TicketLinks {
        let head = ["Link to CCH", "Condition ID", "Supplier (manual)"];
        let mut grid = Cells::new(3, &[&head]);
        for (row, (formula, key)) in (4..).zip(formulas) {
            let content = Content {
                value: Value::Text((*key).to_owned()),
                formula: Some(Formula::Own((*formula).to_owned())),
            };
            grid.0.insert((row, 1), content);
        }
        read_ticket_links(&grid)
    }

    #[test]
    fn test_read_ticket_links_finds_the_address_of_the_lowest_row() {
        for formula in [
            r#"HYPERLINK("https://new.example/browse/"&"ABC-2","ABC-2")"#,
            r#"HYPERLINK("https://new.example/browse/ABC-2","ABC-2")"#,
        ] {
            let old = r#"HYPERLINK("https://old.example/"&"ABC-1","ABC-1")"#;
            let own = links(&[(old, "ABC-1"), (formula, "ABC-2"), ("A1&B1", "ABC-3")]);
            assert_eq!(
                own.url(" ABC-7 ").as_deref(),
                Some("https://new.example/browse/ABC-7"),
                "{formula}"
            );
        }
    }

    #[test]
    fn test_read_ticket_links_takes_no_other_address() {
        for formula in [
            r#"HYPERLINK("file:///C:/x/"&"ABC-1","ABC-1")"#,
            r#"HYPERLINK("https://example.com/page","ABC-1")"#,
            r#"HYPERLINK(B1&"/","ABC-1")"#,
            r#"HYPERLINK(""#,
        ] {
            assert_eq!(
                links(&[(formula, "ABC-1")]),
                TicketLinks::default(),
                "{formula}"
            );
        }
        assert_eq!(read_ticket_links(&Cells::default()), TicketLinks::default());
        assert_eq!(TicketLinks::default().url("ABC-1"), None);
    }

    #[test]
    fn test_url_is_only_for_tickets() {
        let own = links(&[(
            r#"HYPERLINK("https://a.example/"&"ABC-1","ABC-1")"#,
            "ABC-1",
        )]);
        for text in ["", "ABC", "see ABC-1", "A\"B-1", "../x-1", "-1"] {
            assert_eq!(own.url(text), None, "{text}");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_url_never_breaks_out_of_a_formula(key in ".{0,12}") {
            let own = TicketLinks { base: Some("https://a.example/".to_owned()) };
            if let Some(url) = own.url(&key) {
                prop_assert!(!url.contains(['"', ' ', '&']));
            }
        }
    }
}
