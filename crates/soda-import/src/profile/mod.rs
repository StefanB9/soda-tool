//! One profile per source: which columns it reads and the rows it produces.

mod articles;
mod corrections;
mod purchases;
mod rates;
mod sales;

pub use articles::{ArticleRow, articles};
pub use corrections::{CorrectionRow, corrections};
pub use purchases::{PurchaseRow, purchases};
pub use rates::{RateRow, RateStatus, rates};
pub use sales::{SalesRow, sales};
