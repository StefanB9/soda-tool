//! Building a base series from the current rows, or from supplier figures.

mod figures;
mod imported;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use rust_decimal::Decimal;
use soda_core::{BaseKind, Contractor, Currency, Flow, Measure, Month, Period, Scope};

use super::SqliteStore;
use crate::{
    BaseReport, BaseSource, Clock, ContractorEntry, Origin, Reason, Unusable, base::Buckets,
};

impl<C: Clock> SqliteStore<C> {
    pub(super) async fn read_base_series(
        &self,
        scope: &Scope,
        measure: Measure,
        period: Period,
        currency: Currency,
        source: BaseSource,
    ) -> Result<BaseReport> {
        let mut collector = Collector {
            scope,
            period,
            currency,
            buckets: Buckets::new(measure, currency),
            unusable: Vec::new(),
        };
        match source {
            BaseSource::Figures => self.collect_figures(&mut collector, measure).await?,
            BaseSource::Imported => self.collect_imported(&mut collector, measure).await?,
        }
        Ok(BaseReport {
            series: collector
                .buckets
                .finish()
                .context("cannot form the base series")?,
            unusable: collector.unusable,
        })
    }
}

/// Gathers a base's amounts and left-out rows.
pub(super) struct Collector<'a> {
    pub(super) scope: &'a Scope,
    period: Period,
    pub(super) currency: Currency,
    buckets: Buckets,
    pub(super) unusable: Vec<Unusable>,
}

impl Collector<'_> {
    /// The months the base period touches.
    pub(super) fn months(&self) -> (Month, Month) {
        (
            Month::containing(self.period.start()),
            Month::containing(self.period.end()),
        )
    }

    /// The base period.
    pub(super) fn period(&self) -> Period {
        self.period
    }

    /// Records a row left out.
    pub(super) fn leave_out(&mut self, origin: Origin, reason: Reason) {
        self.unusable.push(Unusable { origin, reason });
    }

    /// Adds `amount` for `period`, or leaves the row out if its days reach
    /// outside the base period.
    pub(super) fn add(&mut self, origin: Origin, period: Period, amount: Decimal) -> Result<()> {
        if self.period.contains(period.start()) && self.period.contains(period.end()) {
            self.buckets.add(period, amount)?;
        } else {
            self.leave_out(origin, Reason::CrossesPeriod);
        }
        Ok(())
    }

    /// Adds `amount` for a whole month.
    pub(super) fn add_month(
        &mut self,
        origin: Origin,
        month: Month,
        amount: Decimal,
    ) -> Result<()> {
        self.add(origin, month.period()?, amount)
    }
}

/// The flow a base kind counts, for matching rows against the scope.
pub(super) fn flow(base: BaseKind) -> Flow {
    match base {
        BaseKind::Purchases => Flow::Purchase,
        BaseKind::Sales => Flow::Sale { autoship: false },
        BaseKind::AutoshipSales => Flow::Sale { autoship: true },
    }
}

/// Contractors by company code and by purchasing org.
pub(super) struct Contractors {
    by_code: BTreeMap<String, Contractor>,
    by_org: BTreeMap<String, BTreeSet<Contractor>>,
}

impl Contractors {
    pub(super) fn new(entries: Vec<ContractorEntry>) -> Self {
        let mut by_code = BTreeMap::new();
        let mut by_org: BTreeMap<String, BTreeSet<Contractor>> = BTreeMap::new();
        for entry in entries {
            by_org
                .entry(entry.purchasing_org.as_str().to_owned())
                .or_default()
                .insert(entry.contractor.clone());
            by_code.insert(entry.company_code.as_str().to_owned(), entry.contractor);
        }
        Self { by_code, by_org }
    }

    pub(super) fn by_code(&self, code: &str) -> Option<&Contractor> {
        self.by_code.get(code)
    }

    /// The contractors of a purchasing org: none, one, or (ambiguous) more.
    pub(super) fn by_org(&self, org: &str) -> Vec<&Contractor> {
        self.by_org
            .get(org)
            .map_or_else(Vec::new, |set| set.iter().collect())
    }
}
