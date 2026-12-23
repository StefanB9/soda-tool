//! `cargo xtask try-write`: tries safe writing on a workbook by hand.

use std::{fs, path::Path};

use anyhow::{Context, Result, bail};
use soda_excel::{CellRef, CellValue, Change, Workbook, differing_parts, save_new};
use tracing::info;

/// Writes the changes to a new file and logs every part that differs.
pub(crate) fn run(input: &Path, output: &Path, changes: &[Change]) -> Result<()> {
    let before = fs::read(input).with_context(|| format!("cannot read {}", input.display()))?;
    let after = Workbook::open(before.clone())
        .and_then(|workbook| workbook.with_changes(changes))
        .with_context(|| format!("cannot change {}", input.display()))?;
    save_new(output, &after)?;
    info!(cells = changes.len(), output = %output.display(), "saved");
    for difference in differing_parts(&before, &after)? {
        info!("{difference}");
    }
    info!("every other part is identical");
    Ok(())
}

/// Reads `Sheet!H7=value`. A number becomes a number, nothing clears the
/// cell, a second "=" starts a formula, anything else is text.
pub(crate) fn parse_change(text: &str) -> Result<Change> {
    // Sheet names may hold "!" and "=": take the first "!" that a cell and
    // "=" follow.
    for (at, _) in text.match_indices('!') {
        let (sheet, rest) = (&text[..at], &text[at + 1..]);
        if let Some((cell, value)) = rest.split_once('=')
            && !sheet.is_empty()
            && let Ok(cell) = cell.parse::<CellRef>()
        {
            let value = if value.is_empty() {
                CellValue::Empty
            } else if let Some(formula) = value.strip_prefix('=') {
                CellValue::Formula {
                    text: formula.to_owned(),
                    replaces: None,
                }
            } else if let Ok(number) = value.parse() {
                CellValue::Number(number)
            } else {
                CellValue::Text(value.to_owned())
            };
            return Ok(Change {
                sheet: sheet.to_owned(),
                cell,
                value,
            });
        }
    }
    bail!("\"{text}\" is not like Sheet!H7=123.45")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(sheet: &str, cell: &str, value: CellValue) -> Result<Change> {
        Ok(Change {
            sheet: sheet.to_owned(),
            cell: cell.parse()?,
            value,
        })
    }

    #[test]
    fn test_parse_change_reads_every_kind_of_value() -> Result<()> {
        for (text, value) in [
            ("My Sheet!H7=-123.45", CellValue::Number("-123.45".parse()?)),
            ("My Sheet!H7=", CellValue::Empty),
            (
                "My Sheet!H7=a=b!C3=d",
                CellValue::Text("a=b!C3=d".to_owned()),
            ),
            (
                "My Sheet!H7==2*A1",
                CellValue::Formula {
                    text: "2*A1".to_owned(),
                    replaces: None,
                },
            ),
        ] {
            assert_eq!(parse_change(text)?, change("My Sheet", "H7", value)?);
        }
        Ok(())
    }

    #[test]
    fn test_parse_change_allows_signs_in_the_sheet_name() -> Result<()> {
        assert_eq!(
            parse_change("a=b! c!A1=1")?,
            change("a=b! c", "A1", CellValue::Number(1.into()))?
        );
        Ok(())
    }

    #[test]
    fn test_parse_change_rejects_incomplete_text() {
        for text in ["", "Sheet!H7", "H7=1", "!H7=1", "Sheet!7H=1", "Sheet=1"] {
            assert!(parse_change(text).is_err(), "{text}");
        }
    }

    #[test]
    fn test_run_reports_a_missing_input() {
        let missing = Path::new("no-such-workbook.xlsx");
        assert!(
            run(missing, Path::new("out.xlsx"), &[])
                .is_err_and(|error| { error.to_string().contains("no-such-workbook.xlsx") })
        );
    }
}
