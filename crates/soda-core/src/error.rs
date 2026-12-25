//! Reasons why an input cannot be used.

use thiserror::Error;

/// Why an input cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoreError {
    /// The query result lacks a column.
    #[error("the query result has no column for the {0}")]
    MissingColumn(&'static str),
    /// A line of the query result cannot be read.
    #[error("line {line} of the query result: {reason}")]
    BadLine {
        /// The line, counted from 1.
        line: u64,
        /// What is wrong with it.
        reason: String,
    },
    /// The query result has no lines.
    #[error("the query result is empty")]
    NoLines,
    /// A sheet does not have the expected headers.
    #[error("the sheet has no {0}")]
    MissingHeader(&'static str),
    /// A sheet lacks a column.
    #[error("the sheet has no column \"{0}\"")]
    NoColumn(String),
    /// A line of a supplier's report cannot be read.
    #[error("row {row} of the report has {reason}")]
    BadReport {
        /// The row, counted from 1.
        row: u32,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// A line of a file for accounting cannot be read.
    #[error("row {row} of the file has {reason}")]
    BadOutput {
        /// The row, counted from 1.
        row: u32,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// A posting from SAP cannot be read.
    #[error("row {row} of the SAP postings has {reason}")]
    BadPosting {
        /// The row, counted from 1.
        row: u32,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// There are no postings.
    #[error("the file has no SAP postings")]
    NoPostings,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_core_error_messages_name_the_cause() {
        assert_eq!(
            CoreError::NoColumn("Vendor".to_owned()).to_string(),
            "the sheet has no column \"Vendor\""
        );
        for (error, message) in [
            (
                CoreError::MissingColumn("supplier"),
                "the query result has no column for the supplier",
            ),
            (
                CoreError::BadLine {
                    line: 3,
                    reason: "no quarter".to_owned(),
                },
                "line 3 of the query result: no quarter",
            ),
            (CoreError::NoLines, "the query result is empty"),
            (
                CoreError::MissingHeader("row with Q1 to Q4"),
                "the sheet has no row with Q1 to Q4",
            ),
            (
                CoreError::BadReport {
                    row: 4,
                    reason: "no month",
                },
                "row 4 of the report has no month",
            ),
            (
                CoreError::BadOutput {
                    row: 5,
                    reason: "no amount",
                },
                "row 5 of the file has no amount",
            ),
            (
                CoreError::BadPosting {
                    row: 6,
                    reason: "no amount",
                },
                "row 6 of the SAP postings has no amount",
            ),
            (CoreError::NoPostings, "the file has no SAP postings"),
        ] {
            assert_eq!(error.to_string(), message);
        }
    }
}
