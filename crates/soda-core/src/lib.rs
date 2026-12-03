//! soda-core: the domain logic, with no I/O and no UI.

mod currency;
mod error;
mod money;

pub use currency::Currency;
pub use error::CoreError;
pub use money::Money;
