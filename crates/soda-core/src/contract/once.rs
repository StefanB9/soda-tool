//! When a condition is invoiced only once, and for which time.

use super::dates;
use crate::calendar::{date, day, last_day};

/// The invoice date of a condition of a supplementary agreement, with the time
/// it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Once {
    /// The invoice date as it is written.
    pub date: String,
    /// The invoice date, counted from 1970-01-01. One that its month does not
    /// have is the month's last day.
    pub due: Option<u32>,
    /// The first day it is for.
    pub from: Option<u32>,
    /// The last day it is for.
    pub until: Option<u32>,
}

impl Once {
    /// True if the date does not exist as it is written.
    pub fn is_corrected(&self) -> bool {
        self.due.is_some() && dates(&self.date).is_empty()
    }

    /// A short name such as "Q2" or "H1", if the invoice date ends such a
    /// time.
    pub fn label(&self) -> Option<String> {
        let (year, month, _) = self.due.and_then(date)?;
        if month % 3 != 0 || last_day(year, month) != self.due {
            return None;
        }
        let half = month / 6;
        let is_half = month % 6 == 0 && self.from == day(year, month - 5, 1);
        Some(if is_half {
            format!("H{half}")
        } else {
            format!("Q{}", month / 3)
        })
    }
}
