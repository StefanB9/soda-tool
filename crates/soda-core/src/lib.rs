//! soda-core: the domain logic, with no I/O and no UI.

mod currency;
mod error;
mod money;
mod period;
mod quantity;

pub use currency::Currency;
pub use error::CoreError;
pub use money::Money;
pub use period::Period;
pub use quantity::{GrowthPct, Rate, Tonnes};
