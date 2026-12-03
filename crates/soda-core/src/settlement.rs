//! Settling a condition: interim claims on account and the final true-up.

use jiff::civil::Date;

use crate::{Condition, ConditionKind, CoreError, Driver, Figures, Money};

/// When a condition is claimed before its period ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettlementPlan(Plan);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Plan {
    AtPeriodEnd,
    Interim(Vec<Date>),
    Instalments(Vec<(Date, Money)>),
}

impl SettlementPlan {
    /// One claim, when the period has ended.
    pub fn at_period_end() -> Self {
        Self(Plan::AtPeriodEnd)
    }

    /// Claims on account at each cut-off date, for volume conditions; the dates
    /// must ascend.
    pub fn interim(dates: Vec<Date>) -> Result<Self, CoreError> {
        ascending(dates.iter().copied())?;
        Ok(Self(Plan::Interim(dates)))
    }

    /// Instalments of a fixed amount, each claimed on its due date; the dates
    /// must ascend.
    pub fn instalments(instalments: Vec<(Date, Money)>) -> Result<Self, CoreError> {
        ascending(instalments.iter().map(|&(due, _)| due))?;
        Ok(Self(Plan::Instalments(instalments)))
    }

    fn names(&self, date: Date) -> bool {
        match &self.0 {
            Plan::AtPeriodEnd => false,
            Plan::Interim(dates) => dates.contains(&date),
            Plan::Instalments(instalments) => instalments.iter().any(|&(due, _)| due == date),
        }
    }
}

/// What to claim from the supplier at one settlement date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claim {
    cut_off: Date,
    is_final: bool,
    entitlement: Money,
    amount: Money,
}

impl Claim {
    /// The date the claim settles up to.
    pub fn cut_off(&self) -> Date {
        self.cut_off
    }

    /// Whether this is the true-up at period end.
    pub fn is_final(&self) -> bool {
        self.is_final
    }

    /// Everything earned up to the cut-off, rounded for booking.
    pub fn entitlement(&self) -> Money {
        self.entitlement
    }

    /// What to claim now: the entitlement less earlier claims. Negative when
    /// the supplier is owed a refund.
    pub fn amount(&self) -> Money {
        self.amount
    }
}

impl Condition {
    /// The claim at `cut_off`, a date of `plan` or the period's last day, given
    /// what has been claimed before. Interim claims pay the tier reached so far
    /// on the base so far; the final claim trues up to the full-period amount.
    pub fn claim(
        &self,
        plan: &SettlementPlan,
        figures: &Figures,
        cut_off: Date,
        claimed_so_far: Money,
    ) -> Result<Claim, CoreError> {
        self.check_fits(plan)?;
        let is_final = cut_off == self.period().end();
        if !is_final && !plan.names(cut_off) {
            return Err(CoreError::NotASettlementDate(cut_off));
        }
        let entitlement = match &plan.0 {
            _ if is_final => self.calculate(figures)?.amount(),
            Plan::Instalments(instalments) => instalments
                .iter()
                .filter(|&&(due, _)| due <= cut_off)
                .try_fold(Money::zero(self.currency()), |sum, &(_, part)| {
                    sum.checked_add(part)
                })?,
            Plan::AtPeriodEnd | Plan::Interim(_) => self
                .evaluate(&self.totals(&figures.through(cut_off))?)?
                .amount(),
        }
        .round_for_booking();
        Ok(Claim {
            cut_off,
            is_final,
            entitlement,
            amount: entitlement.checked_sub(claimed_so_far)?,
        })
    }

    /// Checks the plan suits the condition: interim dates for volume conditions
    /// inside the period, instalments for fixed ones adding up to the amount.
    fn check_fits(&self, plan: &SettlementPlan) -> Result<(), CoreError> {
        let period = self.period();
        match (&plan.0, self.kind()) {
            (Plan::AtPeriodEnd, _) => Ok(()),
            (Plan::Interim(_), ConditionKind::Fixed { .. })
            | (Plan::Instalments(_), ConditionKind::Rated { .. }) => Err(CoreError::PlanDoesNotFit),
            (
                Plan::Interim(_),
                ConditionKind::Rated {
                    driver: Driver::Growth { .. },
                    ..
                },
            ) => Err(CoreError::NoInterimOnGrowth),
            (Plan::Interim(dates), ConditionKind::Rated { .. }) => {
                match dates
                    .iter()
                    .find(|&&d| d < period.start() || d >= period.end())
                {
                    Some(&outside) => Err(CoreError::InvalidSettlementDate(outside)),
                    None => Ok(()),
                }
            }
            (Plan::Instalments(instalments), ConditionKind::Fixed { amount }) => {
                if let Some(&(outside, _)) =
                    instalments.iter().find(|&&(due, _)| !period.contains(due))
                {
                    return Err(CoreError::InvalidSettlementDate(outside));
                }
                let found = instalments
                    .iter()
                    .try_fold(Money::zero(self.currency()), |sum, &(_, part)| {
                        sum.checked_add(part)
                    })?;
                if found == *amount {
                    Ok(())
                } else {
                    Err(CoreError::InstalmentsMissAmount {
                        expected: *amount,
                        found,
                    })
                }
            }
        }
    }
}

/// Checks dates strictly ascend, naming the first that does not.
fn ascending(dates: impl Iterator<Item = Date>) -> Result<(), CoreError> {
    let mut previous: Option<Date> = None;
    for date in dates {
        if previous.is_some_and(|before| date <= before) {
            return Err(CoreError::InvalidSettlementDate(date));
        }
        previous = Some(date);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use jiff::civil::Date;
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;
    use crate::{
        BaseKind, BaseSeries, BaseSpec, Condition, ConditionId, ConditionKind, CoreError, Driver,
        Figures, GrowthForm, Measure, Money, Rate, Schedule, TierPoint, TierRule,
        test_support::{dec, eur, euros, monthly, property, scope, supplier, year},
    };

    fn purchases() -> Result<BaseSpec> {
        Ok(BaseSpec::new(scope(BaseKind::Purchases)?, Measure::Value))
    }

    /// From 0: 1%, from 1M: 2%, retroactively.
    fn tiers() -> Result<Schedule> {
        Ok(Schedule::new(
            TierRule::Retroactive,
            vec![
                TierPoint::new(Decimal::ZERO, Rate::from_percent(Decimal::ONE)?),
                TierPoint::new(Decimal::from(1_000_000), Rate::from_percent(Decimal::TWO)?),
            ],
        )?)
    }

    fn rated(driver: Driver, schedule: Schedule) -> Result<Condition> {
        let kind = ConditionKind::Rated {
            driver,
            payout: purchases()?,
            schedule,
        };
        let id = ConditionId::new("4711-BONUS")?;
        Ok(Condition::new(id, supplier()?, year(2026)?, eur()?, kind)?)
    }

    fn volume() -> Result<Condition> {
        rated(Driver::Volume(purchases()?), tiers()?)
    }

    fn fixed() -> Result<Condition> {
        let kind = ConditionKind::Fixed {
            amount: euros("12000")?,
        };
        let id = ConditionId::new("4711-WKZ")?;
        Ok(Condition::new(id, supplier()?, year(2026)?, eur()?, kind)?)
    }

    fn date(y: i16, m: i8, d: i8) -> Result<Date> {
        Ok(Date::new(y, m, d)?)
    }

    fn same(series: BaseSeries) -> Figures {
        Figures::new(series.clone(), series)
    }

    fn quarterly() -> Result<SettlementPlan> {
        Ok(SettlementPlan::interim(vec![
            date(2026, 3, 31)?,
            date(2026, 6, 30)?,
            date(2026, 9, 30)?,
        ])?)
    }

    #[test]
    fn test_claim_final_pays_the_whole_entitlement() -> Result<()> {
        let figures = same(monthly(2026, &[(3, 1_500_000, 0), (11, 500_000, 0)])?);
        let plan = SettlementPlan::at_period_end();
        let claim = volume()?.claim(&plan, &figures, date(2026, 12, 31)?, euros("0")?)?;
        assert!(claim.is_final());
        assert_eq!(claim.cut_off(), date(2026, 12, 31)?);
        assert_eq!(claim.entitlement(), euros("40000")?);
        assert_eq!(claim.amount(), euros("40000")?);
        Ok(())
    }

    #[test]
    fn test_claim_interim_uses_the_tier_achieved_so_far() -> Result<()> {
        let figures = same(monthly(2026, &[(2, 800_000, 0), (10, 1_200_000, 0)])?);
        let plan = quarterly()?;
        let condition = volume()?;
        let interim = condition.claim(&plan, &figures, date(2026, 6, 30)?, euros("0")?)?;
        assert!(!interim.is_final());
        assert_eq!(interim.amount(), euros("8000")?);
        let true_up = condition.claim(&plan, &figures, date(2026, 12, 31)?, interim.amount())?;
        assert_eq!(true_up.entitlement(), euros("40000")?);
        assert_eq!(true_up.amount(), euros("32000")?);
        Ok(())
    }

    #[test]
    fn test_claim_true_up_is_negative_when_returns_shrink_the_base() -> Result<()> {
        let figures = same(monthly(2026, &[(2, 1_200_000, 0), (10, -100_000, 0)])?);
        let claim = volume()?.claim(
            &quarterly()?,
            &figures,
            date(2026, 12, 31)?,
            euros("24000")?,
        )?;
        assert_eq!(claim.amount(), euros("-2000")?);
        Ok(())
    }

    #[test]
    fn test_claim_rounds_the_entitlement_for_booking() -> Result<()> {
        let flat = Schedule::new(
            TierRule::Retroactive,
            vec![TierPoint::new(
                Decimal::ZERO,
                Rate::from_percent(dec("2.5")?)?,
            )],
        )?;
        let condition = rated(Driver::Volume(purchases()?), flat)?;
        let figures = same(monthly(2026, &[(5, 1_234_567, 0)])?);
        let plan = SettlementPlan::at_period_end();
        let claim = condition.claim(&plan, &figures, date(2026, 12, 31)?, euros("0")?)?;
        // 2.5% of 1,234,567 is 30,864.175: the half cent rounds away from zero.
        assert_eq!(claim.entitlement(), euros("30864.18")?);
        assert_eq!(claim.amount(), euros("30864.18")?);
        Ok(())
    }

    #[test]
    fn test_claim_growth_has_no_interim_settlement() -> Result<()> {
        let growth = rated(
            Driver::Growth {
                base: purchases()?,
                form: GrowthForm::WholeBase,
                entered_reference: Some(dec("1000000")?),
            },
            tiers()?,
        )?;
        let figures = same(monthly(2026, &[(2, 800_000, 0)])?);
        assert_eq!(
            growth.claim(&quarterly()?, &figures, date(2026, 6, 30)?, euros("0")?),
            Err(CoreError::NoInterimOnGrowth)
        );
        let plan = SettlementPlan::at_period_end();
        growth.claim(&plan, &figures, date(2026, 12, 31)?, euros("0")?)?;
        Ok(())
    }

    #[test]
    fn test_claim_rejects_a_date_off_the_plan() -> Result<()> {
        let figures = same(monthly(2026, &[(2, 800_000, 0)])?);
        let off = date(2026, 5, 31)?;
        assert_eq!(
            volume()?.claim(&quarterly()?, &figures, off, euros("0")?),
            Err(CoreError::NotASettlementDate(off))
        );
        Ok(())
    }

    #[test]
    fn test_claim_fixed_follows_its_instalments() -> Result<()> {
        let plan = SettlementPlan::instalments(vec![
            (date(2026, 3, 31)?, euros("6000")?),
            (date(2026, 9, 30)?, euros("6000")?),
        ])?;
        let figures = same(BaseSeries::new(eur()?, Vec::new())?);
        let condition = fixed()?;
        let first = condition.claim(&plan, &figures, date(2026, 3, 31)?, euros("0")?)?;
        assert_eq!(first.amount(), euros("6000")?);
        let last = condition.claim(&plan, &figures, date(2026, 12, 31)?, first.amount())?;
        assert_eq!(last.amount(), euros("6000")?);
        Ok(())
    }

    #[test]
    fn test_claim_rejects_instalments_that_miss_the_amount() -> Result<()> {
        let plan = SettlementPlan::instalments(vec![(date(2026, 3, 31)?, euros("5000")?)])?;
        let figures = same(BaseSeries::new(eur()?, Vec::new())?);
        match fixed()?.claim(&plan, &figures, date(2026, 3, 31)?, euros("0")?) {
            Err(CoreError::InstalmentsMissAmount { expected, found }) => {
                assert_eq!((expected, found), (euros("12000")?, euros("5000")?));
            }
            other => bail!("expected InstalmentsMissAmount, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_claim_rejects_a_plan_of_the_wrong_kind() -> Result<()> {
        let figures = same(BaseSeries::new(eur()?, Vec::new())?);
        let instalments = SettlementPlan::instalments(vec![(date(2026, 3, 31)?, euros("1")?)])?;
        let end = date(2026, 12, 31)?;
        assert_eq!(
            volume()?.claim(&instalments, &figures, end, euros("0")?),
            Err(CoreError::PlanDoesNotFit)
        );
        assert_eq!(
            fixed()?.claim(&quarterly()?, &figures, end, euros("0")?),
            Err(CoreError::PlanDoesNotFit)
        );
        Ok(())
    }

    #[test]
    fn test_claim_rejects_plan_dates_outside_the_period() -> Result<()> {
        let figures = same(BaseSeries::new(eur()?, Vec::new())?);
        let late = date(2027, 3, 31)?;
        let plan = SettlementPlan::interim(vec![late])?;
        assert_eq!(
            volume()?.claim(&plan, &figures, date(2026, 12, 31)?, euros("0")?),
            Err(CoreError::InvalidSettlementDate(late))
        );
        Ok(())
    }

    #[test]
    fn test_settlement_plan_rejects_unordered_dates() -> Result<()> {
        let (june, march) = (date(2026, 6, 30)?, date(2026, 3, 31)?);
        assert_eq!(
            SettlementPlan::interim(vec![june, march]),
            Err(CoreError::InvalidSettlementDate(march))
        );
        assert_eq!(
            SettlementPlan::instalments(vec![(june, euros("1")?), (june, euros("1")?)]),
            Err(CoreError::InvalidSettlementDate(june))
        );
        Ok(())
    }

    fn claims_add_up(months: &[(i8, i64, i64)], cuts: &[i8]) -> Result<()> {
        let dates = cuts
            .iter()
            .map(|&m| Ok(date(2026, m, 1)?.last_of_month()))
            .collect::<Result<Vec<_>>>()?;
        let plan = SettlementPlan::interim(dates.clone())?;
        let figures = same(monthly(2026, months)?);
        // Rates with a third decimal make every claim round.
        let odd_tiers = Schedule::new(
            TierRule::Retroactive,
            vec![
                TierPoint::new(Decimal::ZERO, Rate::from_percent(dec("2.5")?)?),
                TierPoint::new(Decimal::from(1_000_000), Rate::from_percent(dec("3.75")?)?),
            ],
        )?;
        let condition = rated(Driver::Volume(purchases()?), odd_tiers)?;
        let mut claimed = Money::zero(eur()?);
        for cut_off in dates.into_iter().chain([date(2026, 12, 31)?]) {
            let claim = condition.claim(&plan, &figures, cut_off, claimed)?;
            claimed = claimed.checked_add(claim.amount())?;
        }
        let entitlement = condition.calculate(&figures)?.amount().round_for_booking();
        anyhow::ensure!(claimed == entitlement, "{claimed} != {entitlement}");
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_claim_interim_claims_and_true_up_add_up_to_the_entitlement(
            months in prop::collection::btree_map(1_i8..=12, -500_000_i64..2_000_000, 0..12)
                .prop_map(|m| m.into_iter().map(|(month, v)| (month, v, 0)).collect::<Vec<_>>()),
            cuts in prop::collection::btree_set(1_i8..=11, 0..5)
                .prop_map(|c| c.into_iter().collect::<Vec<_>>()),
        ) {
            property(claims_add_up(&months, &cuts))?;
        }
    }
}
