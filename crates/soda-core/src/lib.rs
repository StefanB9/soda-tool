//! soda-core: the domain logic, with no I/O and no UI.

mod currency;
mod error;

pub use currency::Currency;
pub use error::CoreError;
