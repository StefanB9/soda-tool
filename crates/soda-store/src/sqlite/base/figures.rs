//! Bases from supplier-report figures.

use anyhow::Result;
use soda_core::{Dimensions, Measure, Tonnes};

use super::{Collector, flow};
use crate::{Clock, Origin, Reason, sqlite::SqliteStore};

impl<C: Clock> SqliteStore<C> {
    pub(super) async fn collect_figures(
        &self,
        collector: &mut Collector<'_>,
        measure: Measure,
    ) -> Result<()> {
        let supplier = collector.scope.supplier().clone();
        let base = collector.scope.base();
        for stored in self.read_figures(&supplier).await? {
            let figure = &stored.figure;
            let overlaps = figure.period.overlap(collector.period()).is_some();
            if figure.base != base || !overlaps {
                continue;
            }
            let dimensions = Dimensions {
                supplier: &supplier,
                flow: flow(base),
                product_group: figure.product_group.as_ref(),
                country: None,
                vendor: None,
            };
            if !collector.scope.matches(&dimensions) {
                continue;
            }
            let origin = Origin::Figure(stored.id);
            let amount = match measure {
                Measure::Value => match figure.value {
                    Some(value) if value.currency() == collector.currency => Ok(value.amount()),
                    Some(value) => Err(Reason::OtherCurrency(value.currency())),
                    None => Err(Reason::NotMeasured),
                },
                Measure::Tonnes => figure.tonnes.map(Tonnes::value).ok_or(Reason::NotMeasured),
            };
            match amount {
                Ok(amount) => collector.add(origin, figure.period, amount)?,
                Err(reason) => collector.leave_out(origin, reason),
            }
        }
        Ok(())
    }
}
