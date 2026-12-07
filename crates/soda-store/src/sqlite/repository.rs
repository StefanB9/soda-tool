//! The SQLite store's side of the repository trait.

use anyhow::Result;
use soda_core::{Currency, Measure, Month, Period, Scope, SupplierId};
use tracing::instrument;

use super::SqliteStore;
use crate::{
    Adjustment, AdjustmentId, BaseReport, BaseSource, BatchReceipt, BatchSummary, Clock,
    ContractorEntry, Figure, FigureId, MappingEntry, NewAdjustment, NewBatch, NewFigure,
    Repository, StoredRate,
};

impl<C: Clock + Sync> Repository for SqliteStore<C> {
    #[instrument(skip_all, fields(company_code = %entry.company_code))]
    async fn set_contractor(&self, entry: &ContractorEntry) -> Result<()> {
        self.write_contractor(entry).await
    }

    #[instrument(skip_all)]
    async fn contractors(&self) -> Result<Vec<ContractorEntry>> {
        self.read_contractors().await
    }

    #[instrument(skip_all, fields(source = %batch.rows.source(), rows = batch.rows.len()))]
    async fn record_batch(&self, batch: &NewBatch) -> Result<BatchReceipt> {
        self.write_batch(batch).await
    }

    #[instrument(skip_all)]
    async fn batches(&self) -> Result<Vec<BatchSummary>> {
        self.read_batches().await
    }

    #[instrument(skip_all, fields(entries = entries.len()))]
    async fn set_mapping(&self, entries: &[MappingEntry]) -> Result<()> {
        self.write_mapping(entries).await
    }

    #[instrument(skip_all)]
    async fn mapping(&self) -> Result<Vec<MappingEntry>> {
        self.read_mapping().await
    }

    #[instrument(skip_all, fields(%first, %last))]
    async fn rates(&self, first: Month, last: Month) -> Result<Vec<StoredRate>> {
        self.read_rates(first, last).await
    }

    #[instrument(skip_all, fields(supplier = %figure.supplier))]
    async fn enter_figure(&self, figure: &NewFigure) -> Result<FigureId> {
        self.write_figure(figure).await
    }

    #[instrument(skip_all, fields(%supplier))]
    async fn figures(&self, supplier: &SupplierId) -> Result<Vec<Figure>> {
        self.read_figures(supplier).await
    }

    #[instrument(skip_all, fields(supplier = %adjustment.supplier, replaces = ?replaces))]
    async fn add_adjustment(
        &self,
        adjustment: &NewAdjustment,
        replaces: Option<AdjustmentId>,
    ) -> Result<AdjustmentId> {
        self.write_adjustment(adjustment, replaces).await
    }

    #[instrument(skip_all, fields(%supplier))]
    async fn adjustments(&self, supplier: &SupplierId) -> Result<Vec<Adjustment>> {
        self.read_adjustments(supplier).await
    }

    #[instrument(skip_all, fields(supplier = %scope.supplier(), ?measure, %currency, ?source))]
    async fn base_series(
        &self,
        scope: &Scope,
        measure: Measure,
        period: Period,
        currency: Currency,
        source: BaseSource,
    ) -> Result<BaseReport> {
        self.read_base_series(scope, measure, period, currency, source)
            .await
    }
}
