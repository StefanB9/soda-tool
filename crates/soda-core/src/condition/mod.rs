//! Conditions: what a supplier agreement pays, and on which bases.

mod calculate;

pub(crate) use calculate::Totals;
pub use calculate::{Figures, Outcome};
use rust_decimal::Decimal;

use crate::{
    ConditionId, CoreError, Currency, Measure, Money, Period, Schedule, Scope, SupplierId, TierRule,
};

/// A base: which lines count, and what of them is measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseSpec {
    scope: Scope,
    measure: Measure,
}

impl BaseSpec {
    /// The lines of `scope`, measured by `measure`.
    pub fn new(scope: Scope, measure: Measure) -> Self {
        Self { scope, measure }
    }

    /// Which lines count.
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// What is measured.
    pub fn measure(&self) -> Measure {
        self.measure
    }
}

/// What a growth condition's rate is paid on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrowthForm {
    /// The whole payout base of the period.
    WholeBase,
    /// Only the payout base's increase over its reference period; a decrease
    /// pays nothing.
    IncreaseOnly {
        /// The payout base's reference value from the agreement, overriding the
        /// figures.
        entered_payout_reference: Option<Money>,
    },
}

/// What picks a rated condition's rate from its schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Driver {
    /// The base's total over the period.
    Volume(BaseSpec),
    /// The base's growth in percent over the same range a year earlier.
    Growth {
        /// The base whose growth is measured.
        base: BaseSpec,
        /// What the rate is paid on.
        form: GrowthForm,
        /// The reference value from the agreement, overriding the figures.
        entered_reference: Option<Decimal>,
    },
}

impl Driver {
    fn base(&self) -> &BaseSpec {
        match self {
            Self::Volume(base) | Self::Growth { base, .. } => base,
        }
    }
}

/// How a condition's amount arises.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "conditions number in the thousands and are matched everywhere: boxing costs \
              clarity, not memory"
)]
pub enum ConditionKind {
    /// A schedule's rate, picked by the driver, on the payout base's value.
    Rated {
        /// What picks the rate.
        driver: Driver,
        /// What the rate multiplies.
        payout: BaseSpec,
        /// The tiers.
        schedule: Schedule,
    },
    /// A fixed amount, earned evenly over the period.
    Fixed {
        /// The amount for the whole period.
        amount: Money,
    },
}

/// One condition of a supplier agreement, validated as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    id: ConditionId,
    supplier: SupplierId,
    period: Period,
    currency: Currency,
    kind: ConditionKind,
}

impl Condition {
    /// A condition; its bases must be the supplier's, its payout a value, its
    /// amounts in its currency, and incremental tiers must run on the payout
    /// base itself.
    pub fn new(
        id: ConditionId,
        supplier: SupplierId,
        period: Period,
        currency: Currency,
        kind: ConditionKind,
    ) -> Result<Self, CoreError> {
        let same_currency = |money: Money| {
            if money.currency() == currency {
                Ok(())
            } else {
                Err(CoreError::CurrencyMismatch {
                    left: currency,
                    right: money.currency(),
                })
            }
        };
        match &kind {
            ConditionKind::Fixed { amount } => same_currency(*amount)?,
            ConditionKind::Rated {
                driver,
                payout,
                schedule,
            } => {
                if payout.measure != Measure::Value {
                    return Err(CoreError::PayoutMustBeValue);
                }
                if [driver.base(), payout]
                    .iter()
                    .any(|base| base.scope.supplier() != &supplier)
                {
                    return Err(CoreError::ForeignSupplier);
                }
                let slices_payout = matches!(driver, Driver::Volume(base) if base == payout);
                if schedule.rule() == TierRule::Incremental && !slices_payout {
                    return Err(CoreError::IncrementalNeedsSameBase);
                }
                if let Driver::Growth {
                    form:
                        GrowthForm::IncreaseOnly {
                            entered_payout_reference: Some(reference),
                        },
                    ..
                } = driver
                {
                    same_currency(*reference)?;
                }
            }
        }
        Ok(Self {
            id,
            supplier,
            period,
            currency,
            kind,
        })
    }

    /// The identifier.
    pub fn id(&self) -> &ConditionId {
        &self.id
    }

    /// The supplier who pays.
    pub fn supplier(&self) -> &SupplierId {
        &self.supplier
    }

    /// The days the condition covers.
    pub fn period(&self) -> Period {
        self.period
    }

    /// The currency it is calculated and paid in.
    pub fn currency(&self) -> Currency {
        self.currency
    }

    /// How its amount arises.
    pub fn kind(&self) -> &ConditionKind {
        &self.kind
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use rust_decimal::Decimal;

    use super::*;
    use crate::{
        BaseKind, ConditionId, CoreError, Country, Currency, Filter, Measure, Money, Rate,
        Schedule, Scope, TierPoint, TierRule,
        test_support::{eur, euros, scope, supplier, supplier_named, year},
    };

    fn flat(percent: i64) -> Result<Schedule> {
        let rate = Rate::from_percent(Decimal::from(percent))?;
        Ok(Schedule::new(
            TierRule::Retroactive,
            vec![TierPoint::new(Decimal::ZERO, rate)],
        )?)
    }

    fn incremental() -> Result<Schedule> {
        let rate = Rate::from_percent(Decimal::ONE)?;
        Ok(Schedule::new(
            TierRule::Incremental,
            vec![TierPoint::new(Decimal::ZERO, rate)],
        )?)
    }

    fn purchases() -> Result<BaseSpec> {
        Ok(BaseSpec::new(scope(BaseKind::Purchases)?, Measure::Value))
    }

    /// The outer result is the fixture's; the inner one is under test.
    fn condition(kind: ConditionKind) -> Result<Result<Condition, CoreError>> {
        let id = ConditionId::new("4711-2026-BONUS")?;
        Ok(Condition::new(id, supplier()?, year(2026)?, eur()?, kind))
    }

    #[test]
    fn test_condition_new_keeps_its_parts() -> Result<()> {
        let kind = ConditionKind::Fixed {
            amount: euros("12000")?,
        };
        let condition = condition(kind.clone())??;
        assert_eq!(condition.id().as_str(), "4711-2026-BONUS");
        assert_eq!(condition.supplier(), &supplier()?);
        assert_eq!(condition.period(), year(2026)?);
        assert_eq!(condition.currency(), eur()?);
        assert_eq!(condition.kind(), &kind);
        Ok(())
    }

    #[test]
    fn test_condition_new_rejects_payout_measured_in_tonnes() -> Result<()> {
        let kind = ConditionKind::Rated {
            driver: Driver::Volume(purchases()?),
            payout: BaseSpec::new(scope(BaseKind::Purchases)?, Measure::Tonnes),
            schedule: flat(2)?,
        };
        assert_eq!(condition(kind)?, Err(CoreError::PayoutMustBeValue));
        Ok(())
    }

    #[test]
    fn test_condition_new_rejects_incremental_tiers_on_another_driver() -> Result<()> {
        let sales = BaseSpec::new(scope(BaseKind::Sales)?, Measure::Value);
        let growth = Driver::Growth {
            base: purchases()?,
            form: GrowthForm::WholeBase,
            entered_reference: None,
        };
        for driver in [Driver::Volume(sales), growth] {
            let kind = ConditionKind::Rated {
                driver,
                payout: purchases()?,
                schedule: incremental()?,
            };
            assert_eq!(condition(kind)?, Err(CoreError::IncrementalNeedsSameBase));
        }
        Ok(())
    }

    #[test]
    fn test_condition_new_accepts_incremental_tiers_on_the_payout_base() -> Result<()> {
        let kind = ConditionKind::Rated {
            driver: Driver::Volume(purchases()?),
            payout: purchases()?,
            schedule: incremental()?,
        };
        condition(kind)??;
        Ok(())
    }

    #[test]
    fn test_condition_new_rejects_a_base_of_another_supplier() -> Result<()> {
        let other = Scope::new(
            supplier_named("0815")?,
            BaseKind::Sales,
            Filter::all(),
            Filter::exclude("country", [Country::from_code("CH")?])?,
        )?;
        let kind = ConditionKind::Rated {
            driver: Driver::Volume(BaseSpec::new(other, Measure::Tonnes)),
            payout: purchases()?,
            schedule: flat(2)?,
        };
        assert_eq!(condition(kind)?, Err(CoreError::ForeignSupplier));
        Ok(())
    }

    #[test]
    fn test_condition_new_rejects_amounts_in_another_currency() -> Result<()> {
        let usd = Currency::from_code("USD")?;
        let fixed = ConditionKind::Fixed {
            amount: Money::new(Decimal::ONE, usd),
        };
        let increase = ConditionKind::Rated {
            driver: Driver::Growth {
                base: purchases()?,
                form: GrowthForm::IncreaseOnly {
                    entered_payout_reference: Some(Money::new(Decimal::ONE, usd)),
                },
                entered_reference: None,
            },
            payout: purchases()?,
            schedule: flat(2)?,
        };
        for kind in [fixed, increase] {
            match condition(kind)? {
                Err(CoreError::CurrencyMismatch { left, right }) => {
                    assert_eq!((left, right), (eur()?, usd));
                }
                other => bail!("expected CurrencyMismatch, got {other:?}"),
            }
        }
        Ok(())
    }

    #[test]
    fn test_base_spec_accessors_return_scope_and_measure() -> Result<()> {
        let spec = purchases()?;
        assert_eq!(spec.scope(), &scope(BaseKind::Purchases)?);
        assert_eq!(spec.measure(), Measure::Value);
        Ok(())
    }
}
