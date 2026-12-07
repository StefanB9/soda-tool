//! Reading a workbook's sheets from bytes.

use std::io::Cursor;

use calamine::{Data, Reader, SheetVisible, open_workbook_auto_from_rs};

use crate::{Cell, ImportError};

static EMPTY: Cell = Cell::Empty;

/// One sheet's cells, addressed by row and column counted from 0 at cell A1.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    name: String,
    rows: Vec<Vec<Cell>>,
}

impl Sheet {
    /// A sheet from rows starting at A1, for building grids in tests and
    /// tools.
    pub fn from_rows(name: impl Into<String>, rows: Vec<Vec<Cell>>) -> Self {
        Self {
            name: name.into(),
            rows,
        }
    }

    /// The sheet's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The number of rows up to the last one holding data.
    pub fn height(&self) -> usize {
        self.rows.len()
    }

    /// One row's cells; empty beyond the data.
    pub fn row(&self, row: usize) -> &[Cell] {
        self.rows.get(row).map_or(&[], Vec::as_slice)
    }

    /// One cell; empty beyond the data.
    pub fn cell(&self, row: usize, column: usize) -> &Cell {
        self.row(row).get(column).unwrap_or(&EMPTY)
    }

    /// A copy in which blank cells of `columns` in `rows` repeat the value of
    /// the previous listed row, as BI suppresses repeated keys.
    pub(crate) fn filled_down(&self, rows: &[usize], columns: &[usize]) -> Self {
        let mut filled = self.clone();
        let mut previous: Option<usize> = None;
        for &row in rows {
            if let Some(above) = previous {
                for &column in columns {
                    if filled.cell(row, column).text().is_none() {
                        let value = filled.cell(above, column).clone();
                        if let Some(cells) = filled.rows.get_mut(row) {
                            if cells.len() <= column {
                                cells.resize(column + 1, Cell::Empty);
                            }
                            if let Some(cell) = cells.get_mut(column) {
                                *cell = value;
                            }
                        }
                    }
                }
            }
            previous = Some(row);
        }
        filled
    }

    /// The row number Excel shows for row index `row`.
    pub fn excel_row(row: usize) -> usize {
        row + 1
    }
}

/// The names of the workbook's sheets, in order.
pub fn sheet_names(bytes: &[u8]) -> Result<Vec<String>, ImportError> {
    let workbook = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|error| ImportError::Workbook(error.to_string()))?;
    Ok(workbook.sheet_names())
}

/// The names of the sheets a user sees, in order: hidden sheets, such as the
/// ones Analysis for Office keeps its state in, are left out.
pub fn visible_sheet_names(bytes: &[u8]) -> Result<Vec<String>, ImportError> {
    let workbook = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|error| ImportError::Workbook(error.to_string()))?;
    Ok(workbook
        .sheets_metadata()
        .iter()
        .filter(|sheet| sheet.visible == SheetVisible::Visible)
        .map(|sheet| sheet.name.clone())
        .collect())
}

/// The sheet named `name`.
pub fn read_sheet(bytes: &[u8], name: &str) -> Result<Sheet, ImportError> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|error| ImportError::Workbook(error.to_string()))?;
    if !workbook.sheet_names().iter().any(|sheet| sheet == name) {
        return Err(ImportError::MissingSheet(name.to_owned()));
    }
    let range = workbook
        .worksheet_range(name)
        .map_err(|error| ImportError::Workbook(error.to_string()))?;
    let (top, left) = range
        .start()
        .map_or((0, 0), |(row, column)| (row as usize, column as usize));
    let mut rows = Vec::with_capacity(top + range.height());
    rows.resize_with(top, Vec::new);
    for data_row in range.rows() {
        let mut row = Vec::with_capacity(left + data_row.len());
        row.resize(left, Cell::Empty);
        row.extend(data_row.iter().map(cell));
        while row.last() == Some(&Cell::Empty) {
            row.pop();
        }
        rows.push(row);
    }
    Ok(Sheet::from_rows(name, rows))
}

fn cell(data: &Data) -> Cell {
    match data {
        Data::Empty => Cell::Empty,
        Data::String(text) | Data::DateTimeIso(text) | Data::DurationIso(text) => {
            Cell::Text(text.clone())
        }
        // SAFETY: Excel itself stores numbers as doubles, so an integer cell
        // never holds more precision than `f64` carries.
        #[expect(clippy::cast_precision_loss, reason = "Excel numbers are doubles")]
        Data::Int(number) => Cell::Number(*number as f64),
        Data::Float(number) => Cell::Number(*number),
        Data::Bool(value) => Cell::Bool(*value),
        Data::DateTime(moment) => Cell::Number(moment.as_f64()),
        Data::Error(error) => Cell::Error(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};

    use super::*;
    use crate::{
        Cell, ImportError,
        test_support::{n, t, xlsx},
    };

    #[test]
    fn test_sheet_names_lists_sheets_in_order() -> Result<()> {
        let bytes = xlsx(&[("Purchases", 0, &[vec![t("a")]]), ("Rates", 0, &[])])?;
        assert_eq!(sheet_names(&bytes)?, vec!["Purchases", "Rates"]);
        Ok(())
    }

    #[test]
    fn test_visible_sheet_names_leave_out_hidden_sheets() -> Result<()> {
        let mut workbook = rust_xlsxwriter::Workbook::new();
        // The first sheet is the active one, which Excel never hides.
        workbook.add_worksheet().set_name("Data")?;
        workbook
            .add_worksheet()
            .set_name("_hidden")?
            .set_hidden(true);
        let bytes = workbook.save_to_buffer()?;
        assert_eq!(sheet_names(&bytes)?, ["Data", "_hidden"]);
        assert_eq!(visible_sheet_names(&bytes)?, ["Data"]);
        Ok(())
    }

    #[test]
    fn test_read_sheet_keeps_cell_kinds() -> Result<()> {
        let rows = [vec![t("Vendor"), n(200_004.0), Cell::Bool(true)]];
        let bytes = xlsx(&[("Data", 0, &rows)])?;
        let sheet = read_sheet(&bytes, "Data")?;
        assert_eq!(sheet.name(), "Data");
        assert_eq!(sheet.cell(0, 0), &t("Vendor"));
        assert_eq!(sheet.cell(0, 1), &n(200_004.0));
        assert_eq!(sheet.cell(0, 2), &Cell::Bool(true));
        Ok(())
    }

    #[test]
    fn test_read_sheet_counts_rows_as_excel_does() -> Result<()> {
        let rows = [vec![t("first")], vec![], vec![t("third")]];
        let bytes = xlsx(&[("Data", 4, &rows)])?;
        let sheet = read_sheet(&bytes, "Data")?;
        assert_eq!(sheet.height(), 7);
        assert_eq!(sheet.cell(4, 0), &t("first"));
        assert_eq!(sheet.cell(5, 0), &Cell::Empty);
        assert_eq!(sheet.cell(6, 0), &t("third"));
        assert_eq!(Sheet::excel_row(6), 7);
        Ok(())
    }

    #[test]
    fn test_sheet_cell_outside_the_data_is_empty() -> Result<()> {
        let bytes = xlsx(&[("Data", 0, &[vec![t("a")]])])?;
        let sheet = read_sheet(&bytes, "Data")?;
        assert_eq!(sheet.cell(10, 10), &Cell::Empty);
        assert_eq!(sheet.row(10).len(), 0);
        Ok(())
    }

    #[test]
    fn test_read_sheet_reports_missing_sheet() -> Result<()> {
        let bytes = xlsx(&[("Data", 0, &[vec![t("a")]])])?;
        match read_sheet(&bytes, "Other") {
            Err(ImportError::MissingSheet(name)) => assert_eq!(name, "Other"),
            other => bail!("expected MissingSheet, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_read_sheet_rejects_non_workbooks() {
        assert!(matches!(
            read_sheet(b"not a workbook", "Data"),
            Err(ImportError::Workbook(_))
        ));
        assert!(matches!(
            sheet_names(b"not a workbook"),
            Err(ImportError::Workbook(_))
        ));
    }

    #[test]
    fn test_sheet_from_rows_builds_test_grids() {
        let sheet = Sheet::from_rows("Grid", vec![vec![t("a"), t("b")]]);
        assert_eq!(sheet.cell(0, 1), &t("b"));
        assert_eq!(sheet.height(), 1);
    }
}
