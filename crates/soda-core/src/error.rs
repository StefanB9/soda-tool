//! Domain errors of the core.

use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::{Currency, Money, Period};

/// Recoverable, matchable errors of the core.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// An input failed validation.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// A currency code is not one the engine supports.
    #[error("unknown currency: {0}")]
    UnknownCurrency(String),
    /// Arithmetic combined amounts in two different currencies.
    #[error("currency mismatch: {left} vs {right}")]
    CurrencyMismatch {
        /// The currency of the left operand.
        left: Currency,
        /// The currency of the right operand.
        right: Currency,
    },
    /// A calculation exceeded the range of a decimal.
    #[error("arithmetic overflow")]
    Overflow,
    /// A rate below zero, given in percent.
    #[error("negative rate: {0}%")]
    NegativeRate(Decimal),
    /// Growth was measured against a reference of zero.
    #[error("growth reference is zero")]
    ZeroGrowthReference,
    /// A period's end lies before its start.
    #[error("period ends before it starts: {start} to {end}")]
    InvalidPeriod {
        /// The first day.
        start: Date,
        /// The last day.
        end: Date,
    },
    /// Date arithmetic left the supported calendar range.
    #[error("date out of range")]
    DateOutOfRange,
    /// A year and month that name no supported calendar month.
    #[error("invalid month: {year}-{month}")]
    InvalidMonth {
        /// The year given.
        year: i16,
        /// The month given.
        month: i8,
    },
    /// An identifier was blank.
    #[error("empty {kind} identifier")]
    EmptyIdentifier {
        /// What the identifier names, such as `"supplier"`.
        kind: &'static str,
    },
    /// A country code is not an upper-case ISO 3166 alpha-2 code.
    #[error("invalid country code: {0:?}")]
    InvalidCountry(String),
    /// An include or exclude filter listed no members.
    #[error("empty {dimension} filter")]
    EmptyFilter {
        /// The dimension filtered, such as `"country"`.
        dimension: &'static str,
    },
    /// A country filter was set on a purchase base, whose lines carry no
    /// country.
    #[error("a country filter needs a sales base")]
    CountryFilterNeedsSales,
    /// A restricted vendor filter was set on a sales base, whose lines carry no
    /// vendor.
    #[error("a vendor filter needs a purchase base")]
    VendorFilterNeedsPurchases,
    /// Two buckets of one base series share days, so they would be counted
    /// twice.
    #[error("buckets overlap: {first} and {second}")]
    OverlappingBuckets {
        /// The earlier bucket.
        first: Period,
        /// The bucket that starts inside it.
        second: Period,
    },
    /// A bucket reaches outside the condition period it was given for.
    #[error("bucket {bucket} lies outside {period}")]
    BucketOutsidePeriod {
        /// The bucket's days.
        bucket: Period,
        /// The condition period.
        period: Period,
    },
    /// A tier schedule has no points.
    #[error("tier schedule has no points")]
    EmptySchedule,
    /// Tier thresholds do not strictly ascend.
    #[error("tier thresholds must ascend: {previous} then {next}")]
    UnorderedThresholds {
        /// The earlier threshold.
        previous: Decimal,
        /// The threshold that does not exceed it.
        next: Decimal,
    },
    /// An interpolated schedule has fewer than two points to draw a line
    /// between.
    #[error("interpolation needs at least two tier points")]
    InterpolationNeedsTwoPoints,
    /// Incremental tiers slice the payout base itself, so the driver must equal
    /// it.
    #[error("incremental tiers need the driver to be the payout base")]
    IncrementalNeedsSameBase,
    /// A rate can only multiply a value, not a weight.
    #[error("a payout base must be measured in value")]
    PayoutMustBeValue,
    /// A base belongs to a supplier other than the condition's.
    #[error("a base belongs to another supplier than the condition")]
    ForeignSupplier,
    /// A growth calculation found neither reference figures nor an entered
    /// reference.
    #[error("no reference for the {base} base")]
    MissingReference {
        /// Which base lacks one: `"driver"` or `"payout"`.
        base: &'static str,
    },
    /// An estimate was asked for before the condition period starts.
    #[error("estimate date {as_of} lies before the period starts on {start}")]
    EstimateBeforePeriod {
        /// The estimate date.
        as_of: Date,
        /// The first day of the period.
        start: Date,
    },
    /// Last year's figures up to the estimate date add up to zero, so they give
    /// no shape.
    #[error("prior-year profile has no figures up to the estimate date")]
    ProfileUnusable,
    /// Growth conditions settle only at period end.
    #[error("growth conditions have no interim settlement")]
    NoInterimOnGrowth,
    /// A claim was asked for on a date the settlement plan does not name.
    #[error("{0} is not a settlement date of the condition")]
    NotASettlementDate(Date),
    /// A fixed condition's instalments do not add up to its amount.
    #[error("instalments add up to {found}, not {expected}")]
    InstalmentsMissAmount {
        /// The condition's amount.
        expected: Money,
        /// The instalments' sum.
        found: Money,
    },
    /// Interim dates on a fixed condition, or instalments on a rated one.
    #[error("settlement plan does not fit the condition kind")]
    PlanDoesNotFit,
    /// A settlement date is out of order or outside the condition period.
    #[error("settlement date {0} is out of order or outside the period")]
    InvalidSettlementDate(Date),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_core_error_invalid_input_display() {
        assert_eq!(
            CoreError::InvalidInput("empty name".to_owned()).to_string(),
            "invalid input: empty name"
        );
    }

    #[test]
    fn test_core_error_unknown_currency_display() {
        assert_eq!(
            CoreError::UnknownCurrency("XYZ".to_owned()).to_string(),
            "unknown currency: XYZ"
        );
    }

    #[test]
    fn test_core_error_currency_mismatch_display() -> anyhow::Result<()> {
        let error = CoreError::CurrencyMismatch {
            left: Currency::from_code("EUR")?,
            right: Currency::from_code("USD")?,
        };
        assert_eq!(error.to_string(), "currency mismatch: EUR vs USD");
        Ok(())
    }

    #[test]
    fn test_core_error_overflow_display() {
        assert_eq!(CoreError::Overflow.to_string(), "arithmetic overflow");
    }

    #[test]
    fn test_core_error_negative_rate_display() {
        assert_eq!(
            CoreError::NegativeRate(Decimal::new(-15, 1)).to_string(),
            "negative rate: -1.5%"
        );
    }

    #[test]
    fn test_core_error_zero_growth_reference_display() {
        assert_eq!(
            CoreError::ZeroGrowthReference.to_string(),
            "growth reference is zero"
        );
    }

    #[test]
    fn test_core_error_invalid_period_display() -> anyhow::Result<()> {
        let error = CoreError::InvalidPeriod {
            start: Date::new(2026, 12, 31)?,
            end: Date::new(2026, 1, 1)?,
        };
        assert_eq!(
            error.to_string(),
            "period ends before it starts: 2026-12-31 to 2026-01-01"
        );
        Ok(())
    }

    #[test]
    fn test_core_error_date_out_of_range_display() {
        assert_eq!(CoreError::DateOutOfRange.to_string(), "date out of range");
    }

    #[test]
    fn test_core_error_invalid_month_display() {
        assert_eq!(
            CoreError::InvalidMonth {
                year: 2026,
                month: 13
            }
            .to_string(),
            "invalid month: 2026-13"
        );
    }

    #[test]
    fn test_core_error_empty_identifier_display() {
        assert_eq!(
            CoreError::EmptyIdentifier { kind: "supplier" }.to_string(),
            "empty supplier identifier"
        );
    }

    #[test]
    fn test_core_error_invalid_country_display() {
        assert_eq!(
            CoreError::InvalidCountry("deu".to_owned()).to_string(),
            "invalid country code: \"deu\""
        );
    }

    #[test]
    fn test_core_error_empty_filter_display() {
        assert_eq!(
            CoreError::EmptyFilter {
                dimension: "country"
            }
            .to_string(),
            "empty country filter"
        );
    }

    #[test]
    fn test_core_error_country_filter_needs_sales_display() {
        assert_eq!(
            CoreError::CountryFilterNeedsSales.to_string(),
            "a country filter needs a sales base"
        );
    }

    fn january() -> anyhow::Result<Period> {
        Ok(Period::new(
            Date::new(2026, 1, 1)?,
            Date::new(2026, 1, 31)?,
        )?)
    }

    #[test]
    fn test_core_error_vendor_filter_needs_purchases_display() {
        assert_eq!(
            CoreError::VendorFilterNeedsPurchases.to_string(),
            "a vendor filter needs a purchase base"
        );
    }

    #[test]
    fn test_core_error_overlapping_buckets_display() -> anyhow::Result<()> {
        let error = CoreError::OverlappingBuckets {
            first: january()?,
            second: Period::new(Date::new(2026, 1, 15)?, Date::new(2026, 2, 14)?)?,
        };
        assert_eq!(
            error.to_string(),
            "buckets overlap: 2026-01-01..=2026-01-31 and 2026-01-15..=2026-02-14"
        );
        Ok(())
    }

    #[test]
    fn test_core_error_bucket_outside_period_display() -> anyhow::Result<()> {
        let error = CoreError::BucketOutsidePeriod {
            bucket: january()?,
            period: Period::new(Date::new(2026, 2, 1)?, Date::new(2026, 12, 31)?)?,
        };
        assert_eq!(
            error.to_string(),
            "bucket 2026-01-01..=2026-01-31 lies outside 2026-02-01..=2026-12-31"
        );
        Ok(())
    }

    #[test]
    fn test_core_error_empty_schedule_display() {
        assert_eq!(
            CoreError::EmptySchedule.to_string(),
            "tier schedule has no points"
        );
    }

    #[test]
    fn test_core_error_unordered_thresholds_display() {
        let error = CoreError::UnorderedThresholds {
            previous: Decimal::from(2),
            next: Decimal::ONE,
        };
        assert_eq!(error.to_string(), "tier thresholds must ascend: 2 then 1");
    }

    #[test]
    fn test_core_error_interpolation_needs_two_points_display() {
        assert_eq!(
            CoreError::InterpolationNeedsTwoPoints.to_string(),
            "interpolation needs at least two tier points"
        );
    }

    #[test]
    fn test_core_error_incremental_needs_same_base_display() {
        assert_eq!(
            CoreError::IncrementalNeedsSameBase.to_string(),
            "incremental tiers need the driver to be the payout base"
        );
    }

    #[test]
    fn test_core_error_payout_must_be_value_display() {
        assert_eq!(
            CoreError::PayoutMustBeValue.to_string(),
            "a payout base must be measured in value"
        );
    }

    #[test]
    fn test_core_error_foreign_supplier_display() {
        assert_eq!(
            CoreError::ForeignSupplier.to_string(),
            "a base belongs to another supplier than the condition"
        );
    }

    #[test]
    fn test_core_error_missing_reference_display() {
        assert_eq!(
            CoreError::MissingReference { base: "driver" }.to_string(),
            "no reference for the driver base"
        );
    }

    #[test]
    fn test_core_error_estimate_before_period_display() -> anyhow::Result<()> {
        let error = CoreError::EstimateBeforePeriod {
            as_of: Date::new(2025, 12, 31)?,
            start: Date::new(2026, 1, 1)?,
        };
        assert_eq!(
            error.to_string(),
            "estimate date 2025-12-31 lies before the period starts on 2026-01-01"
        );
        Ok(())
    }

    #[test]
    fn test_core_error_profile_unusable_display() {
        assert_eq!(
            CoreError::ProfileUnusable.to_string(),
            "prior-year profile has no figures up to the estimate date"
        );
    }

    #[test]
    fn test_core_error_no_interim_on_growth_display() {
        assert_eq!(
            CoreError::NoInterimOnGrowth.to_string(),
            "growth conditions have no interim settlement"
        );
    }

    #[test]
    fn test_core_error_not_a_settlement_date_display() -> anyhow::Result<()> {
        assert_eq!(
            CoreError::NotASettlementDate(Date::new(2026, 5, 31)?).to_string(),
            "2026-05-31 is not a settlement date of the condition"
        );
        Ok(())
    }

    #[test]
    fn test_core_error_instalments_miss_amount_display() -> anyhow::Result<()> {
        let eur = Currency::from_code("EUR")?;
        let error = CoreError::InstalmentsMissAmount {
            expected: Money::new(Decimal::from(12000), eur),
            found: Money::new(Decimal::from(5000), eur),
        };
        assert_eq!(
            error.to_string(),
            "instalments add up to 5000 EUR, not 12000 EUR"
        );
        Ok(())
    }

    #[test]
    fn test_core_error_plan_does_not_fit_display() {
        assert_eq!(
            CoreError::PlanDoesNotFit.to_string(),
            "settlement plan does not fit the condition kind"
        );
    }

    #[test]
    fn test_core_error_invalid_settlement_date_display() -> anyhow::Result<()> {
        assert_eq!(
            CoreError::InvalidSettlementDate(Date::new(2027, 3, 31)?).to_string(),
            "settlement date 2027-03-31 is out of order or outside the period"
        );
        Ok(())
    }
}
