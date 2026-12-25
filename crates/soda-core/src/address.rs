//! Cell addresses as text.

/// The most rows taken from one range; whole columns are no links.
const MOST_ROWS: usize = 50;

/// A column's letters: 1 is A, 27 is AA.
pub(crate) fn column_letters(mut column: u32) -> String {
    let mut letters = Vec::with_capacity(3);
    while column > 0 {
        letters.push(char::from_u32(u32::from('A') + (column - 1) % 26).unwrap_or('A'));
        column = (column - 1) / 26;
    }
    letters.iter().rev().collect()
}

/// The rows a formula refers to on its own sheet, with all rows of a range.
pub(crate) fn own_rows(formula: &str) -> Vec<u32> {
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '$' | '_' | '.' | '!' | ':' | '\'');
    let mut rows = Vec::new();
    // Texts in quotes and names with spaces stand at odd positions.
    for plain in formula.split('"').step_by(2) {
        for part in plain.split_inclusive(|c| !is_part(c)) {
            // A name before a bracket is a function, such as LOG10.
            if part.contains(['!', '\'', '(']) {
                continue;
            }
            let part = part.trim_end_matches(|c| !is_part(c));
            let (first, last) = part.split_once(':').unwrap_or((part, part));
            if let (Some((_, top)), Some((_, bottom))) = (cell(first), cell(last)) {
                rows.extend((top..=bottom).take(MOST_ROWS));
            }
        }
    }
    rows
}

/// Reads `T4`, `$T$4` and the like as column and row.
fn cell(text: &str) -> Option<(u32, u32)> {
    let text = text.strip_prefix('$').unwrap_or(text);
    let digits = text.find(|c: char| !c.is_ascii_uppercase())?;
    let (letters, row) = text.split_at(digits);
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let column = letters.bytes().fold(0, |column, letter| {
        column * 26 + u32::from(letter - b'A') + 1
    });
    let row = row.strip_prefix('$').unwrap_or(row);
    if !row.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((column, row.parse().ok()?))
}

/// True for three cells side by side on another sheet, such as
/// `Info!$T$4:$V$4`.
pub(crate) fn is_three_cells(text: &str) -> bool {
    let Some((sheet, cells)) = text.rsplit_once('!') else {
        return false;
    };
    let quoted = sheet
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .is_some_and(|name| !name.is_empty() && !name.replace("\'\'", "").contains('\''));
    if !quoted && !is_plain_name(sheet) {
        return false;
    }
    let Some((first, last)) = cells.split_once(':') else {
        return false;
    };
    matches!(
        (cell(first), cell(last)),
        (Some((from, top)), Some((to, bottom))) if top == bottom && to == from + 2
    )
}

/// True for a sheet name that formulas write without quotes.
fn is_plain_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// A sheet's name as formulas write it.
pub(crate) fn sheet_name(name: &str) -> String {
    if is_plain_name(name) {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_own_rows_leaves_out_other_sheets_and_texts() {
        for (formula, rows) in [
            ("CN466", vec![466]),
            (
                "IF(SUM($BO331:$BO333)>13000000,1,13000000)",
                vec![331, 332, 333],
            ),
            ("IF(BO526+(BO527*Info!J4)>1,1,1)", vec![526, 527]),
            ("AVERAGE(Info!$N$5:$P$5)*A1", vec![1]),
            ("'My sheet'!A1+IF(B2=\"C3\",0,ROUND(D4,2))", vec![2, 4]),
            ("SUM(A:A)+LOG10(2)", vec![]),
        ] {
            assert_eq!(own_rows(formula), rows, "{formula}");
        }
    }

    #[test]
    fn test_column_letters_match_excel() {
        for (column, letters) in [
            (1, "A"),
            (26, "Z"),
            (27, "AA"),
            (702, "ZZ"),
            (16_384, "XFD"),
        ] {
            assert_eq!(column_letters(column), letters);
            assert_eq!(cell(&format!("${letters}$7")), Some((column, 7)));
        }
    }

    #[test]
    fn test_is_three_cells_needs_one_row_on_a_named_sheet() {
        for text in ["Info!$T$4:$V$4", "Info!T4:V4", "'It''s'!Z1:AB1"] {
            assert!(is_three_cells(text), "{text}");
        }
        for text in [
            "Info!T4:V5",
            "Info!T4:U4",
            "T4:V4",
            "a b!T4:V4",
            "'a'b'!T4:V4",
            "Info!T:V",
        ] {
            assert!(!is_three_cells(text), "{text}");
        }
    }

    #[test]
    fn test_sheet_name_is_quoted_if_needed() {
        assert_eq!(sheet_name("Info"), "Info");
        assert_eq!(sheet_name("It's 1"), "'It''s 1'");
        assert_eq!(sheet_name("2026"), "'2026'");
    }
}
