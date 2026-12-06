//! One profile per source: which columns it reads and the rows it produces.

mod articles;
mod corrections;
mod purchases;
mod sales;

pub use articles::{ArticleRow, articles};
pub use corrections::{CorrectionRow, corrections};
pub use purchases::{PurchaseRow, purchases};
pub use sales::{SalesRow, sales};
