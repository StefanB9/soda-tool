//! Pages that show what Excel calculated, and what to say if that is old.

use std::path::PathBuf;

use gpui_kit::SharedString;
use soda_excel::Results;

use super::{OpenScreen, Work};
use crate::files;

impl OpenScreen {
    /// The workbooks whose results a page shows.
    pub(super) fn calculated_by_excel(&self, work: Work) -> Vec<PathBuf> {
        match work {
            Work::Check | Work::Calculate | Work::Outputs | Work::Accruals => {
                self.workbook.iter().cloned().collect()
            }
            Work::Tickets => self.workbooks(),
            Work::Review | Work::Contracts | Work::Reporting | Work::Postings => Vec::new(),
        }
    }
}

/// What to say about results that are not up to date. Only the tickets are
/// shown with old ones.
pub(super) fn notice(results: Results) -> Option<SharedString> {
    let what = match results {
        Results::Current => return None,
        Results::Unfinished => {
            "Excel saved a workbook before it had finished calculating, so some results can be old."
        }
        Results::Stale => {
            "Excel has not calculated a workbook since the app filled it. Estimates and purchasers \
             can be old, so the file for your colleagues cannot be written."
        }
    };
    Some(format!("{what} {}", files::RECALCULATE).into())
}
