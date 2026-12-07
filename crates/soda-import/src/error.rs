//! Why an import failed.

use std::fmt;

use crate::cell::CellProblem;

/// Why a sheet could not be imported. An import is all-or-nothing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    /// The bytes are not a readable workbook.
    #[error("cannot read the workbook: {0}")]
    Workbook(String),
    /// The named sheet does not exist.
    #[error("the workbook has no sheet {0:?}")]
    MissingSheet(String),
    /// No row holds all the columns the source needs.
    #[error("sheet {sheet:?}: no header row with the columns {}", expected.join(", "))]
    NoHeaderRow {
        /// The sheet searched.
        sheet: String,
        /// The columns the source needs, by their main name.
        expected: Vec<&'static str>,
    },
    /// A crosstab has no month labels right of its key columns.
    #[error("sheet {sheet:?}: no month columns right of the key columns")]
    NoMonthColumns {
        /// The sheet searched.
        sheet: String,
    },
    /// A crosstab labels months 1 to 12 but no year filter says which year.
    #[error("sheet {sheet:?}: months 1 to 12 need a \"Calendar Year\" filter")]
    NoYear {
        /// The sheet read.
        sheet: String,
    },
    /// A crosstab's measure is not one the source can import.
    #[error("sheet {sheet:?}: cannot import the measure {measure:?}")]
    UnknownMeasure {
        /// The sheet read.
        sheet: String,
        /// The measure label, such as a quantity where net sales are needed.
        measure: String,
    },
    /// A per-year sheet has no year labels right of its key columns.
    #[error("sheet {sheet:?}: no year columns right of the key columns")]
    NoYearColumns {
        /// The sheet searched.
        sheet: String,
    },
    /// Cells below the header do not hold what their columns need.
    #[error("sheet {sheet:?}: {} invalid cells{}", problems.len(), first(problems))]
    Rows {
        /// The sheet read.
        sheet: String,
        /// Every invalid cell, in sheet order.
        problems: Vec<RowProblem>,
    },
}

fn first(problems: &[RowProblem]) -> String {
    problems
        .first()
        .map_or_else(String::new, |problem| format!(", first at {problem}"))
}

/// One invalid cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowProblem {
    /// The sheet row, counted from 1 as Excel shows it.
    pub row: usize,
    /// The column, by its main name.
    pub column: &'static str,
    /// What is wrong.
    pub problem: CellProblem,
}

impl fmt::Display for RowProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "row {}, column {:?}: {}",
            self.row, self.column, self.problem
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::CellProblem;

    #[test]
    fn test_import_error_workbook_display() {
        assert_eq!(
            ImportError::Workbook("bad zip".to_owned()).to_string(),
            "cannot read the workbook: bad zip"
        );
    }

    #[test]
    fn test_import_error_missing_sheet_display() {
        assert_eq!(
            ImportError::MissingSheet("EKV".to_owned()).to_string(),
            "the workbook has no sheet \"EKV\""
        );
    }

    #[test]
    fn test_import_error_no_header_row_display() {
        let error = ImportError::NoHeaderRow {
            sheet: "EKV".to_owned(),
            expected: vec!["Vendor", "Company code"],
        };
        assert_eq!(
            error.to_string(),
            "sheet \"EKV\": no header row with the columns Vendor, Company code"
        );
    }

    #[test]
    fn test_import_error_no_month_columns_display() {
        assert_eq!(
            ImportError::NoMonthColumns {
                sheet: "Cube".to_owned()
            }
            .to_string(),
            "sheet \"Cube\": no month columns right of the key columns"
        );
    }

    #[test]
    fn test_import_error_no_year_display() {
        assert_eq!(
            ImportError::NoYear {
                sheet: "Cube".to_owned()
            }
            .to_string(),
            "sheet \"Cube\": months 1 to 12 need a \"Calendar Year\" filter"
        );
    }

    #[test]
    fn test_import_error_unknown_measure_display() {
        assert_eq!(
            ImportError::UnknownMeasure {
                sheet: "Sales Cube".to_owned(),
                measure: "PrcPosQty".to_owned(),
            }
            .to_string(),
            "sheet \"Sales Cube\": cannot import the measure \"PrcPosQty\""
        );
    }

    #[test]
    fn test_import_error_no_year_columns_display() {
        assert_eq!(
            ImportError::NoYearColumns {
                sheet: "DnA".to_owned()
            }
            .to_string(),
            "sheet \"DnA\": no year columns right of the key columns"
        );
    }
    #[test]
    fn test_import_error_rows_display_counts_and_shows_the_first() {
        let error = ImportError::Rows {
            sheet: "EKV".to_owned(),
            problems: vec![
                RowProblem {
                    row: 5,
                    column: "Vendor",
                    problem: CellProblem::Missing,
                },
                RowProblem {
                    row: 9,
                    column: "Amount",
                    problem: CellProblem::NotANumber("x".to_owned()),
                },
            ],
        };
        assert_eq!(
            error.to_string(),
            "sheet \"EKV\": 2 invalid cells, first at row 5, column \"Vendor\": a value is \
             required"
        );
    }

    #[test]
    fn test_row_problem_display() {
        let problem = RowProblem {
            row: 9,
            column: "Amount",
            problem: CellProblem::NotANumber("x".to_owned()),
        };
        assert_eq!(
            problem.to_string(),
            "row 9, column \"Amount\": not a number: \"x\""
        );
    }
}
