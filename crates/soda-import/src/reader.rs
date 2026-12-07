//! Reading a sheet's data rows column by column, collecting every problem.

use rust_decimal::Decimal;
use soda_core::{CoreError, Month};

use crate::{
    Cell, CellProblem, ImportError, RowProblem, Sheet,
    header::{Column, Header, find_header},
};

/// Reads typed values from a sheet below its header. Invalid cells are
/// recorded rather than returned, so one pass reports all of them.
pub(crate) struct Reader<'a> {
    sheet: &'a Sheet,
    header: Header,
    problems: Vec<RowProblem>,
}

impl<'a> Reader<'a> {
    /// A reader positioned on the header row naming `columns`.
    pub(crate) fn new(sheet: &'a Sheet, columns: &[Column]) -> Result<Self, ImportError> {
        Ok(Self {
            sheet,
            header: find_header(sheet, columns)?,
            problems: Vec::new(),
        })
    }

    /// The rows holding data.
    pub(crate) fn data_rows(&self, columns: &[Column]) -> Vec<usize> {
        self.header.data_rows(self.sheet, columns)
    }

    /// The text of an optional column.
    pub(crate) fn optional_text(&self, row: usize, column: &Column) -> Option<String> {
        self.cell(row, column).text()
    }

    /// Whether all of `columns` are blank in `row`.
    pub(crate) fn is_blank(&self, row: usize, columns: &[&Column]) -> bool {
        columns
            .iter()
            .all(|column| self.cell(row, column).text().is_none())
    }

    /// A required value, read by `parse`; a blank or unreadable cell records a
    /// problem.
    pub(crate) fn required<T>(
        &mut self,
        row: usize,
        column: &Column,
        parse: impl FnOnce(&Cell) -> Result<Option<T>, CellProblem>,
    ) -> Option<T> {
        match parse(self.cell(row, column)) {
            Ok(Some(value)) => Some(value),
            Ok(None) => self.problem(row, column, CellProblem::Missing),
            Err(problem) => self.problem(row, column, problem),
        }
    }

    /// A required number.
    pub(crate) fn decimal(&mut self, row: usize, column: &Column) -> Option<Decimal> {
        self.required(row, column, Cell::decimal)
    }

    /// An optional number; an unreadable cell records a problem.
    pub(crate) fn optional_decimal(&mut self, row: usize, column: &Column) -> Option<Decimal> {
        match self.cell(row, column).decimal() {
            Ok(value) => value,
            Err(problem) => self.problem(row, column, problem),
        }
    }

    /// A required month from one cell: `MM.YYYY`, `YYYY-MM` or a date.
    pub(crate) fn month_cell(&mut self, row: usize, column: &Column) -> Option<Month> {
        self.required(row, column, |cell| {
            let not_a_month = || {
                CellProblem::Invalid(format!(
                    "not a month: {:?}",
                    cell.text().unwrap_or_default()
                ))
            };
            if let Cell::Number(_) = cell {
                return cell
                    .date()
                    .map(|date| date.map(Month::containing))
                    .map_err(|_| not_a_month());
            }
            let Some(text) = cell.text() else {
                return Ok(None);
            };
            let month = match text.split_once('.') {
                Some((month, year)) if month.len() == 2 && year.len() == 4 => month
                    .parse()
                    .ok()
                    .zip(year.parse().ok())
                    .and_then(|(month, year)| Month::new(year, month).ok()),
                _ => text.parse().ok(),
            };
            month.map(Some).ok_or_else(not_a_month)
        })
    }

    /// A number that reads as zero when blank.
    pub(crate) fn decimal_or_zero(&mut self, row: usize, column: &Column) -> Option<Decimal> {
        self.required(row, column, |cell| {
            cell.decimal()
                .map(|value| Some(value.unwrap_or(Decimal::ZERO)))
        })
    }

    /// A required text value made into a domain type by `make`.
    pub(crate) fn text<T>(
        &mut self,
        row: usize,
        column: &Column,
        make: impl FnOnce(String) -> Result<T, CoreError>,
    ) -> Option<T> {
        self.required(row, column, |cell| {
            cell.text()
                .map(|text| make(text).map_err(|error| CellProblem::Invalid(error.to_string())))
                .transpose()
        })
    }

    /// The month from a year column and a posting-period column (1 to 12).
    pub(crate) fn month(&mut self, row: usize, year: &Column, period: &Column) -> Option<Month> {
        let year_value = self.required(row, year, |cell| whole::<i16>(cell, "a year"));
        let period_value = self.required(row, period, |cell| whole::<i8>(cell, "a month"));
        let (year_value, period_value) = (year_value?, period_value?);
        match Month::new(year_value, period_value) {
            Ok(month) => Some(month),
            Err(error) => self.problem(row, period, CellProblem::Invalid(error.to_string())),
        }
    }

    /// The header found.
    pub(crate) fn header(&self) -> &Header {
        &self.header
    }

    /// An optional number at a column index, such as a crosstab month column;
    /// an unreadable cell records a problem under `name`.
    pub(crate) fn decimal_at(
        &mut self,
        row: usize,
        column: usize,
        name: &'static str,
    ) -> Option<Decimal> {
        match self.sheet.cell(row, column).decimal() {
            Ok(value) => value,
            Err(problem) => {
                self.problems.push(RowProblem {
                    row: Sheet::excel_row(row),
                    column: name,
                    problem,
                });
                None
            }
        }
    }

    /// Records a problem not tied to one cell's parsing.
    pub(crate) fn problem<T>(
        &mut self,
        row: usize,
        column: &Column,
        problem: CellProblem,
    ) -> Option<T> {
        self.problems.push(RowProblem {
            row: Sheet::excel_row(row),
            column: column.name(),
            problem,
        });
        None
    }

    /// The parsed rows, or every problem found.
    pub(crate) fn finish<T>(self, rows: Vec<T>) -> Result<Vec<T>, ImportError> {
        if self.problems.is_empty() {
            Ok(rows)
        } else {
            Err(ImportError::Rows {
                sheet: self.sheet.name().to_owned(),
                problems: self.problems,
            })
        }
    }

    fn cell(&self, row: usize, column: &Column) -> &'a Cell {
        self.header.cell(self.sheet, row, column)
    }
}

/// A whole number that fits `T`.
fn whole<T: TryFrom<Decimal>>(cell: &Cell, what: &str) -> Result<Option<T>, CellProblem> {
    let invalid =
        || CellProblem::Invalid(format!("not {what}: {:?}", cell.text().unwrap_or_default()));
    match cell.decimal()? {
        None => Ok(None),
        Some(value) if value.fract().is_zero() => {
            T::try_from(value).map(Some).map_err(|_| invalid())
        }
        Some(_) => Err(invalid()),
    }
}
