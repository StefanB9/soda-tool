//! What goes into the files for accounting: what is still open, and how the
//! files are laid out.

mod files;
mod history;
mod item;
mod past;
mod period;
mod read;
mod shares;
#[cfg(test)]
pub(crate) mod tests;

pub use self::{
    files::{OutputCell, OutputSheet, ServiceCodes, price_sheet, service_sheets, upload_rows},
    history::{Before, Billed},
    item::{Billing, Hold, OutputItem, Progress, items},
    past::{Layout, PastFile, Reasons},
    period::Period,
    read::{OutputBook, OutputCondition, OutputSheets},
    shares::{Share, Tidied},
};
pub(crate) use self::{history::is_rounding, shares::cents};

/// The two files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutputKind {
    /// Purchase price reductions, one line per account.
    PriceReduction,
    /// Services, one line per condition.
    Service,
}
