//! Reasons to refuse a workbook or a change.

use std::path::PathBuf;

use thiserror::Error;

use crate::cell::CellRef;

/// Why a workbook or a change was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExcelError {
    /// The text is not a cell reference inside Excel's grid.
    #[error("\"{0}\" is not a cell such as H7")]
    InvalidCell(String),
    /// The workbook has no sheet of this name.
    #[error("the workbook has no sheet named \"{0}\"")]
    UnknownSheet(String),
    /// The sheet has no cells, such as a chart sheet.
    #[error("\"{0}\" is not a worksheet")]
    NotAWorksheet(String),
    /// The target cell's value comes from a formula.
    #[error("{sheet}!{cell} holds a formula")]
    Formula {
        /// The sheet's name.
        sheet: String,
        /// The target cell.
        cell: CellRef,
    },
    /// The formula to replace is no longer in the cell.
    #[error("{sheet}!{cell} does not hold the formula to replace")]
    NoFormula {
        /// The sheet's name.
        sheet: String,
        /// The target cell.
        cell: CellRef,
    },
    /// The new formula is empty, too long, or starts with "=".
    #[error("the formula for {sheet}!{cell} is empty, too long, or starts with \"=\"")]
    InvalidFormula {
        /// The sheet's name.
        sheet: String,
        /// The target cell.
        cell: CellRef,
    },
    /// The same cell is changed twice.
    #[error("{sheet}!{cell} is given more than once")]
    Duplicate {
        /// The sheet's name.
        sheet: String,
        /// The target cell.
        cell: CellRef,
    },
    /// The text is too long for a cell or has characters a file cannot hold.
    #[error("the text for {sheet}!{cell} is too long or has control characters")]
    InvalidText {
        /// The sheet's name.
        sheet: String,
        /// The target cell.
        cell: CellRef,
    },
    /// The file is encrypted, or in the old binary format.
    #[error("the file is encrypted or in the old .xls format")]
    Encrypted,
    /// The file is digitally signed; any change would break the signature.
    #[error("the file is digitally signed")]
    Signed,
    /// The file is not a readable workbook.
    #[error("the file is damaged or not a workbook: {0}")]
    Damaged(String),
    /// The output file is already there.
    #[error("{} already exists", .0.display())]
    AlreadyExists(PathBuf),
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::*;

    #[test]
    fn test_excel_error_messages_name_the_cause() -> Result<()> {
        let sheet = || "Data".to_owned();
        let cell: CellRef = "H7".parse()?;
        let cases = [
            (
                ExcelError::InvalidCell("7H".to_owned()),
                "\"7H\" is not a cell such as H7",
            ),
            (
                ExcelError::UnknownSheet(sheet()),
                "the workbook has no sheet named \"Data\"",
            ),
            (
                ExcelError::NotAWorksheet(sheet()),
                "\"Data\" is not a worksheet",
            ),
            (
                ExcelError::Formula {
                    sheet: sheet(),
                    cell,
                },
                "Data!H7 holds a formula",
            ),
            (
                ExcelError::NoFormula {
                    sheet: sheet(),
                    cell,
                },
                "Data!H7 does not hold the formula to replace",
            ),
            (
                ExcelError::InvalidFormula {
                    sheet: sheet(),
                    cell,
                },
                "the formula for Data!H7 is empty, too long, or starts with \"=\"",
            ),
            (
                ExcelError::Duplicate {
                    sheet: sheet(),
                    cell,
                },
                "Data!H7 is given more than once",
            ),
            (
                ExcelError::InvalidText {
                    sheet: sheet(),
                    cell,
                },
                "the text for Data!H7 is too long or has control characters",
            ),
            (
                ExcelError::Encrypted,
                "the file is encrypted or in the old .xls format",
            ),
            (ExcelError::Signed, "the file is digitally signed"),
            (
                ExcelError::Damaged("no parts".to_owned()),
                "the file is damaged or not a workbook: no parts",
            ),
            (
                ExcelError::AlreadyExists("out.xlsx".into()),
                "out.xlsx already exists",
            ),
        ];
        for (error, message) in cases {
            assert_eq!(error.to_string(), message);
        }
        Ok(())
    }
}
