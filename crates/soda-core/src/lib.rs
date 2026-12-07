//! soda-core: the domain logic, with no I/O and no UI.

mod base;
mod condition;
mod currency;
mod error;
mod estimate;
mod fx;
mod ids;
mod money;
mod month;
mod owner;
mod period;
mod quantity;
mod schedule;
mod scope;
mod settlement;
#[cfg(test)]
mod test_support;

pub use base::{BaseSeries, Bucket, Measure};
pub use condition::{BaseSpec, Condition, ConditionKind, Driver, Figures, GrowthForm, Outcome};
pub use currency::Currency;
pub use error::CoreError;
pub use estimate::{Estimate, EstimateMethod, pro_rata};
pub use fx::RateStatus;
pub use ids::{
    CompanyCode, ConditionId, Contractor, Country, MainSupplierId, ProductGroup, PurchasingOrg,
    SupplierId, SupplierName, VendorNo,
};
pub use money::Money;
pub use month::Month;
pub use owner::Owner;
pub use period::Period;
pub use quantity::{GrowthPct, Rate, Tonnes};
pub use schedule::{BelowFirst, Schedule, TierPoint, TierRule};
pub use scope::{BaseKind, Dimensions, Filter, Flow, Scope};
pub use settlement::{Claim, SettlementPlan};
