//! The rows that a formula names.

/// A cell that a formula names, such as "$C$8", with what follows it.
fn cell_row(text: &str) -> Option<(u32, &str)> {
    let text = text.strip_prefix('$').unwrap_or(text);
    let letters = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    let rest = text.get(letters..).filter(|_| (1..=3).contains(&letters))?;
    let rest = rest.strip_prefix('$').unwrap_or(rest);
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (row, rest) = rest.split_at_checked(digits)?;
    Some((row.parse().ok()?, rest))
}

/// The rows of single cells of a sheet that a formula in it uses. Ranges are
/// left out: they shrink when a row is deleted.
pub(crate) fn rows_used(formula: &str, sheet: &str) -> Vec<u32> {
    let mut rows = Vec::new();
    let mut rest = formula;
    // Whether the next word belongs to another sheet or to a range.
    let mut is_other = false;
    while let Some(first) = rest.chars().next() {
        let quoted = matches!(first, '"' | '\'').then(|| rest.get(1..)?.split_once(first));
        if let Some(Some((name, after))) = quoted {
            is_other = false;
            rest = after;
            if first == '\''
                && let Some(after) = rest.strip_prefix('!')
            {
                is_other = name != sheet;
                rest = after;
            }
            continue;
        }
        // The names in brackets are those of columns and workbooks.
        if first == '[' {
            let end = rest.find(']').unwrap_or(rest.len() - 1);
            rest = rest.get(end + 1..).unwrap_or_default();
            continue;
        }
        let is_word = |c: char| c.is_alphanumeric() || matches!(c, '$' | '_' | '.');
        if !is_word(first) {
            is_other = first == ':';
            rest = rest.get(first.len_utf8()..).unwrap_or_default();
            continue;
        }
        let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
        let (word, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
        rest = after;
        if let Some(after) = rest.strip_prefix('!') {
            is_other = true;
            rest = after;
            continue;
        }
        let is_cell = !is_other && !after.starts_with(['(', ':', '[']);
        if let Some((row, "")) = cell_row(word).filter(|_| is_cell) {
            rows.push(row);
        }
        is_other = false;
    }
    rows
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_rows_used_finds_each_cell(
            cells in prop::collection::vec(("[$]?[A-Z]{1,3}[$]?", 1_u32..10_000), 0..6),
            between in "[-+*/&<>=,() ]",
        ) {
            let rows: Vec<u32> = cells.iter().map(|(_, row)| *row).collect();
            let cells: Vec<String> = cells
                .iter()
                .map(|(column, row)| format!("{column}{row}"))
                .collect();
            // A name before a bracket is a function.
            prop_assume!(between != "(");
            prop_assert_eq!(rows_used(&cells.join(&between), "Sheet"), rows);
        }

        #[test]
        fn test_rows_used_reads_any_text(formula in any::<String>()) {
            rows_used(&formula, "Sheet");
        }
    }

    #[test]
    fn test_rows_used_are_those_of_single_cells() {
        let cases: [(&str, &[u32]); 9] = [
            ("B8", &[8]),
            ("IF($B306=1,$B$307,\"-\")", &[306, 307]),
            ("SUM(A1:A20)+B80", &[80]),
            ("\"B8\"&LOG10(C9)", &[9]),
            ("Other!B8+'No 8'!B8+'My Sheet'!D12", &[12]),
            ("Table1[Col B8]", &[]),
            ("ABCD8+A+8+x_8", &[]),
            ("", &[]),
            ("'open", &[]),
        ];
        for (formula, rows) in cases {
            assert_eq!(rows_used(formula, "My Sheet"), rows, "{formula}");
        }
    }
}
