//! soda-store: the local database of imported rows, mappings and hand-entered
//! figures, and the base series built from them.

mod audit;
mod base;
mod batch;
mod error;
mod manual;
mod repository;
mod rows;
mod sqlite;

pub use audit::{Actor, Clock, SystemClock};
pub use base::{BaseReport, BaseSource, Origin, Reason, Unusable};
pub use batch::{BatchId, BatchReceipt, BatchRows, BatchSummary, NewBatch, Source};
pub use error::StoreError;
pub use manual::{
    Adjustment, AdjustmentId, Figure, FigureId, MappingEntry, NewAdjustment, NewFigure, StoredRate,
};
pub use repository::{ContractorEntry, Repository};
pub use rows::{NewArticleTonnes, NewCorrection, NewPurchase, NewRate, NewSale};
pub use sqlite::SqliteStore;
