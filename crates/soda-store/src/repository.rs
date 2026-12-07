//! The store's operations, as a trait so a shared server database can follow.

use std::future::Future;

use anyhow::Result;
use soda_core::{
    CompanyCode, Contractor, Currency, Measure, Month, Period, PurchasingOrg, Scope, SupplierId,
};

use crate::{
    Adjustment, AdjustmentId, BaseReport, BaseSource, BatchReceipt, BatchSummary, Figure, FigureId,
    MappingEntry, NewAdjustment, NewBatch, NewFigure, StoredRate,
};

/// A contractor and the codes that lead to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractorEntry {
    /// The company code booking for it.
    pub company_code: CompanyCode,
    /// The contractor.
    pub contractor: Contractor,
    /// Its purchasing organisation.
    pub purchasing_org: PurchasingOrg,
}

/// Reads and writes the store.
pub trait Repository {
    /// Records or replaces the contractor of a company code.
    fn set_contractor(&self, entry: &ContractorEntry) -> impl Future<Output = Result<()>> + Send;

    /// Every contractor, by company code.
    fn contractors(&self) -> impl Future<Output = Result<Vec<ContractorEntry>>> + Send;

    /// Stores a parsed import as one batch, all or nothing. It replaces the
    /// months it covers in earlier batches of its source and scope.
    fn record_batch(&self, batch: &NewBatch) -> impl Future<Output = Result<BatchReceipt>> + Send;

    /// Every batch, oldest first, with the months later batches replaced.
    fn batches(&self) -> impl Future<Output = Result<Vec<BatchSummary>>> + Send;

    /// Records or replaces the mapping of each entry's main supplier.
    fn set_mapping(&self, entries: &[MappingEntry]) -> impl Future<Output = Result<()>> + Send;

    /// The whole main-supplier mapping, by main supplier.
    fn mapping(&self) -> impl Future<Output = Result<Vec<MappingEntry>>> + Send;

    /// The current rates of the months from `first` to `last`: per month and
    /// currency the latest final rate, or else the latest provisional one.
    fn rates(
        &self,
        first: Month,
        last: Month,
    ) -> impl Future<Output = Result<Vec<StoredRate>>> + Send;

    /// Enters a supplier-report figure. It supersedes the current figure of
    /// the same supplier, base, product group and period.
    fn enter_figure(&self, figure: &NewFigure) -> impl Future<Output = Result<FigureId>> + Send;

    /// A supplier's current figures, earliest first.
    fn figures(&self, supplier: &SupplierId) -> impl Future<Output = Result<Vec<Figure>>> + Send;

    /// Enters an adjustment, superseding `replaces` if given; to withdraw one,
    /// replace it with a zero amount.
    fn add_adjustment(
        &self,
        adjustment: &NewAdjustment,
        replaces: Option<AdjustmentId>,
    ) -> impl Future<Output = Result<AdjustmentId>> + Send;

    /// A supplier's current adjustments, earliest month first.
    fn adjustments(
        &self,
        supplier: &SupplierId,
    ) -> impl Future<Output = Result<Vec<Adjustment>>> + Send;

    /// The base series of `scope` over `period` in `currency`, from imported
    /// rows or supplier figures, plus the rows of the scope's supplier it
    /// could not count. Rows whose month reaches outside `period` are left
    /// out, as are amounts in other currencies.
    fn base_series(
        &self,
        scope: &Scope,
        measure: Measure,
        period: Period,
        currency: Currency,
        source: BaseSource,
    ) -> impl Future<Output = Result<BaseReport>> + Send;
}
