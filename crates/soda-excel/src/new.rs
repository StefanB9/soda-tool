//! Writes new workbooks.

use anyhow::{Context, Result};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use rust_xlsxwriter::{Format, Formula, Workbook};

/// Days from the first day of Excel's calendar to 1970-01-01.
const EXCEL_TO_1970: u32 = 25_569;

/// A cell of a new workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewCell {
    /// Nothing.
    Empty,
    /// A number, with the up to 15 digits Excel keeps.
    Number(Decimal),
    /// A number shown with thousands separators and cents.
    Amount(Decimal),
    /// A share, shown in percent.
    Share(Decimal),
    /// A text, even if it looks like a number.
    Text(String),
    /// A text that opens an address, as a `HYPERLINK` formula.
    Link {
        /// The text.
        text: String,
        /// The address.
        url: String,
    },
    /// A day, counted from 1970-01-01.
    Day(u32),
    /// A formula, without the leading "=". Excel calculates it when it opens
    /// the file.
    Formula(String),
}

/// A sheet of a new workbook.
#[derive(Debug, Clone, Copy)]
pub struct NewSheet<'a> {
    /// Its name.
    pub name: &'a str,
    /// The number of rows with headers; they stay in view.
    pub head: u32,
    /// Its rows from the top.
    pub rows: &'a [Vec<NewCell>],
}

/// The bytes of a workbook with these sheets.
pub fn new_workbook(sheets: &[NewSheet<'_>]) -> Result<Vec<u8>> {
    let bold = Format::new().set_bold();
    let plain = Format::new();
    let amount = Format::new().set_num_format("#,##0.00");
    let bold_amount = amount.clone().set_bold();
    let date = Format::new().set_num_format("dd.mm.yyyy");
    let share = Format::new().set_num_format("0.00##%");
    let link = Format::new().set_hyperlink();
    let mut book = Workbook::new();
    for new in sheets {
        let sheet = book
            .add_worksheet()
            .set_name(new.name)
            .with_context(|| format!("\"{}\" cannot be a sheet's name", new.name))?;
        sheet.set_freeze_panes(new.head, 0)?;
        for (row, cells) in (0..).zip(new.rows) {
            let format = if row < new.head { &bold } else { &plain };
            for (column, cell) in (0..).zip(cells) {
                match cell {
                    NewCell::Empty => {}
                    NewCell::Number(number) => {
                        let number = number.to_f64().context("a number is too large")?;
                        sheet.write_number_with_format(row, column, number, format)?;
                    }
                    NewCell::Amount(number) => {
                        let number = number.to_f64().context("a number is too large")?;
                        let format = if row < new.head {
                            &bold_amount
                        } else {
                            &amount
                        };
                        sheet.write_number_with_format(row, column, number, format)?;
                    }
                    NewCell::Share(number) => {
                        let number = number.to_f64().context("a number is too large")?;
                        sheet.write_number_with_format(row, column, number, &share)?;
                    }
                    NewCell::Text(text) => {
                        sheet.write_string_with_format(row, column, text, format)?;
                    }
                    NewCell::Link { text, url } => {
                        let quoted = |text: &str| text.replace('"', "\"\"");
                        let formula =
                            format!("HYPERLINK(\"{}\",\"{}\")", quoted(url), quoted(text));
                        let formula = Formula::new(formula).set_result(text);
                        sheet.write_formula_with_format(row, column, formula, &link)?;
                    }
                    NewCell::Formula(text) => {
                        let formula = Formula::new(text);
                        sheet.write_formula_with_format(row, column, formula, format)?;
                    }
                    NewCell::Day(day) => {
                        let serial = f64::from(day.saturating_add(EXCEL_TO_1970));
                        sheet.write_number_with_format(row, column, serial, &date)?;
                    }
                }
            }
        }
        sheet.autofit();
    }
    book.save_to_buffer()
        .context("cannot write the new workbook")
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::*;
    use crate::{StoredFormula, StoredValue, Workbook};

    #[test]
    fn test_new_workbook_reads_back_what_was_written() -> Result<()> {
        let rows = vec![
            vec![NewCell::Text("Ä & <b>".to_owned()), NewCell::Empty],
            vec![
                NewCell::Number(Decimal::new(690_029_855, 2)),
                NewCell::Text("0107".to_owned()),
                NewCell::Day(20_635),
                NewCell::Amount(Decimal::new(-1_234_567, 2)),
                NewCell::Share(Decimal::new(412, 4)),
                NewCell::Formula("COUNTA(A1:A2)".to_owned()),
                NewCell::Link {
                    text: "ABC-1".to_owned(),
                    url: "https://a.example/ABC-1".to_owned(),
                },
            ],
        ];
        let sheets = [
            NewSheet {
                name: "First",
                head: 1,
                rows: &rows,
            },
            NewSheet {
                name: "Second",
                head: 0,
                rows: &[],
            },
        ];
        let book = Workbook::open(new_workbook(&sheets)?)?;
        assert_eq!(book.sheet_names().collect::<Vec<_>>(), ["First", "Second"]);
        let cells = book.cells("First")?;
        let value = |at: &str| {
            let cell = at.parse().ok().and_then(|at| cells.get(at));
            cell.and_then(|cell| cell.value.clone())
        };
        assert_eq!(value("A1"), Some(StoredValue::Text("Ä & <b>".to_owned())));
        assert_eq!(value("B1"), None);
        assert_eq!(
            value("A2"),
            Some(StoredValue::Number(Decimal::new(690_029_855, 2)))
        );
        let formula = "F2".parse().ok().and_then(|at| cells.get(at));
        assert_eq!(
            formula.and_then(|cell| cell.formula.clone()),
            Some(StoredFormula::Own("COUNTA(A1:A2)".to_owned()))
        );
        assert_eq!(value("G2"), Some(StoredValue::Text("ABC-1".to_owned())));
        let link = "G2".parse().ok().and_then(|at| cells.get(at));
        assert_eq!(
            link.and_then(|cell| cell.formula.clone()),
            Some(StoredFormula::Own(
                r#"HYPERLINK("https://a.example/ABC-1","ABC-1")"#.to_owned()
            ))
        );
        assert_eq!(value("B2"), Some(StoredValue::Text("0107".to_owned())));
        assert_eq!(value("E2"), Some(StoredValue::Number(Decimal::new(412, 4))));
        assert_eq!(value("C2"), Some(StoredValue::Number(46_204.into())));
        Ok(())
    }

    #[test]
    fn test_new_workbook_refuses_a_bad_sheet_name() {
        let sheet = NewSheet {
            name: "a/b",
            head: 0,
            rows: &[],
        };
        assert!(new_workbook(&[sheet]).is_err());
    }
}
