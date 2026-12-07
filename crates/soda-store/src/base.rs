//! What a base series is built from, and the rows it could not use.

use std::{collections::BTreeMap, fmt};

use jiff::civil::Date;
use rust_decimal::Decimal;
use soda_core::{
    BaseSeries, Bucket, CompanyCode, CoreError, Currency, MainSupplierId, Measure, Money, Period,
    PurchasingOrg, Tonnes, VendorNo,
};

use crate::{AdjustmentId, BatchId, FigureId, Source};

/// Where a base's figures come from; never both, so nothing counts twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BaseSource {
    /// Imported rows plus adjustments: purchases with corrections, sales,
    /// autoship sales, article tonnes.
    Imported,
    /// Supplier-report figures.
    Figures,
}

/// A base series and the rows of the scope's supplier it had to leave out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseReport {
    /// The monthly (or per-figure) buckets.
    pub series: BaseSeries,
    /// Rows that may belong to the base but could not be counted.
    pub unusable: Vec<Unusable>,
}

/// A row left out of a base, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unusable {
    /// The row.
    pub origin: Origin,
    /// Why it was left out.
    pub reason: Reason,
}

/// Where a left-out row is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// An imported row.
    Row {
        /// Its source.
        source: Source,
        /// Its batch.
        batch: BatchId,
        /// Its sheet row, as Excel counts.
        sheet_row: usize,
    },
    /// A supplier-report figure.
    Figure(FigureId),
    /// An adjustment.
    Adjustment(AdjustmentId),
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Row {
                source,
                batch,
                sheet_row,
            } => write!(f, "{source} batch {batch} row {sheet_row}"),
            Self::Figure(id) => write!(f, "figure {id}"),
            Self::Adjustment(id) => write!(f, "adjustment {id}"),
        }
    }
}

/// Why a row could not be counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// No contractor is recorded for the company code.
    UnknownCompanyCode(CompanyCode),
    /// The sales main supplier is not mapped.
    Unmapped(MainSupplierId),
    /// No contractor is recorded for the mapping's purchasing org.
    UnknownOrg(PurchasingOrg),
    /// Several contractors share the mapping's purchasing org.
    AmbiguousOrg(PurchasingOrg),
    /// The correction's vendor leads to several suppliers.
    AmbiguousVendor(VendorNo),
    /// The amount is in another currency than the base; converting is M5.
    OtherCurrency(Currency),
    /// The row's days reach outside the base period and cannot be split.
    CrossesPeriod,
    /// The figure does not report the measure asked for.
    NotMeasured,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCompanyCode(code) => write!(f, "no contractor for company code {code}"),
            Self::Unmapped(main) => write!(f, "main supplier {main} is not mapped"),
            Self::UnknownOrg(org) => write!(f, "no contractor for purchasing org {org}"),
            Self::AmbiguousOrg(org) => write!(f, "several contractors for purchasing org {org}"),
            Self::AmbiguousVendor(vendor) => {
                write!(f, "vendor {vendor} belongs to several suppliers")
            }
            Self::OtherCurrency(currency) => write!(f, "amount in {currency}"),
            Self::CrossesPeriod => f.write_str("reaches outside the period"),
            Self::NotMeasured => f.write_str("does not report this measure"),
        }
    }
}

/// Sums amounts of one measure per period, then forms the series.
#[derive(Debug)]
pub(crate) struct Buckets {
    measure: Measure,
    currency: Currency,
    sums: BTreeMap<(Date, Date), Decimal>,
}

impl Buckets {
    /// No amounts yet.
    pub(crate) fn new(measure: Measure, currency: Currency) -> Self {
        Self {
            measure,
            currency,
            sums: BTreeMap::new(),
        }
    }

    /// Adds `amount` (a value in the series currency, or tonnes) to `period`.
    pub(crate) fn add(&mut self, period: Period, amount: Decimal) -> Result<(), CoreError> {
        let sum = self
            .sums
            .entry((period.start(), period.end()))
            .or_insert(Decimal::ZERO);
        *sum = sum.checked_add(amount).ok_or(CoreError::Overflow)?;
        Ok(())
    }

    /// The series; periods that overlap without being equal are refused by
    /// the series itself.
    pub(crate) fn finish(self) -> Result<BaseSeries, CoreError> {
        let mut buckets = Vec::with_capacity(self.sums.len());
        for ((start, end), sum) in self.sums {
            let period = Period::new(start, end)?;
            let bucket = match self.measure {
                Measure::Value => Bucket::new(
                    period,
                    Money::new(sum, self.currency),
                    Tonnes::new(Decimal::ZERO),
                ),
                Measure::Tonnes => {
                    Bucket::new(period, Money::zero(self.currency), Tonnes::new(sum))
                }
            };
            buckets.push(bucket);
        }
        BaseSeries::new(self.currency, buckets)
    }
}
#[cfg(test)]
mod tests {
    use anyhow::Result;
    use jiff::civil::date;
    use proptest::prelude::*;
    use rust_decimal::Decimal;
    use soda_core::{Measure, Money, Period};

    use super::*;

    fn eur() -> Result<Currency> {
        Ok(Currency::from_code("EUR")?)
    }

    #[test]
    fn test_buckets_sum_lines_of_the_same_period() -> Result<()> {
        let jan = Period::new(date(2026, 1, 1), date(2026, 1, 31))?;
        let feb = Period::new(date(2026, 2, 1), date(2026, 2, 28))?;
        let mut buckets = Buckets::new(Measure::Value, eur()?);
        buckets.add(feb, Decimal::from(5))?;
        buckets.add(jan, Decimal::from(1))?;
        buckets.add(feb, Decimal::from(2))?;
        let series = buckets.finish()?;
        let values: Vec<(Period, Money)> = series
            .buckets()
            .iter()
            .map(|b| (b.period(), b.value()))
            .collect();
        assert_eq!(
            values,
            vec![
                (jan, Money::new(Decimal::ONE, eur()?)),
                (feb, Money::new(Decimal::from(7), eur()?))
            ]
        );
        Ok(())
    }

    #[test]
    fn test_tonne_buckets_carry_zero_value() -> Result<()> {
        let jan = Period::new(date(2026, 1, 1), date(2026, 1, 31))?;
        let mut buckets = Buckets::new(Measure::Tonnes, eur()?);
        buckets.add(jan, Decimal::from(3))?;
        let series = buckets.finish()?;
        assert_eq!(series.total(Measure::Tonnes)?, Decimal::from(3));
        assert_eq!(series.total(Measure::Value)?, Decimal::ZERO);
        Ok(())
    }

    #[test]
    fn test_reason_and_origin_display() -> Result<()> {
        assert_eq!(
            Reason::Unmapped(MainSupplierId::new("30")?).to_string(),
            "main supplier 30 is not mapped"
        );
        assert_eq!(Reason::OtherCurrency(eur()?).to_string(), "amount in EUR");
        assert_eq!(
            Reason::CrossesPeriod.to_string(),
            "reaches outside the period"
        );
        assert_eq!(
            Origin::Row {
                source: Source::Sales,
                batch: BatchId(2),
                sheet_row: 9
            }
            .to_string(),
            "sales batch #2 row 9"
        );
        assert_eq!(Origin::Figure(FigureId(1)).to_string(), "figure F1");
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_buckets_total_equals_the_lines(lines in prop::collection::vec((1u8..=12, -1_000_000i64..1_000_000), 0..40)) {
            let mut buckets = Buckets::new(Measure::Value, Currency::from_code("EUR")?);
            let mut expected = Decimal::ZERO;
            for (month, cents) in &lines {
                let start = date(2026, i8::try_from(*month)?, 1);
                let amount = Decimal::new(*cents, 2);
                buckets.add(Period::new(start, start.last_of_month())?, amount)?;
                expected += amount;
            }
            let series = buckets.finish()?;
            prop_assert_eq!(series.total(Measure::Value)?, expected);
            let months: std::collections::BTreeSet<u8> = lines.iter().map(|(m, _)| *m).collect();
            prop_assert_eq!(series.buckets().len(), months.len());
        }
    }
}
