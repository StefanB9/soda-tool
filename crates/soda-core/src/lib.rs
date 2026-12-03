//! soda-core: the domain logic, with no I/O and no UI.

mod base;
mod currency;
mod error;
mod ids;
mod money;
mod period;
mod quantity;
mod schedule;
mod scope;
#[cfg(test)]
mod test_support;

pub use base::{BaseSeries, Bucket, Measure};
pub use currency::Currency;
pub use error::CoreError;
pub use ids::{Country, ProductGroup, SupplierId};
pub use money::Money;
pub use period::Period;
pub use quantity::{GrowthPct, Rate, Tonnes};
pub use schedule::{BelowFirst, Schedule, TierPoint, TierRule};
pub use scope::{BaseKind, Dimensions, Filter, Flow, Scope};
