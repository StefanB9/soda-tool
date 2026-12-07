//! Import batches: parsed rows of one source, stored together; a later batch
//! of the same source and scope replaces the months it covers.

use std::{collections::BTreeSet, fmt, str::FromStr};

use jiff::Timestamp;
use soda_core::{CoreError, Month, SupplierId};

use crate::{NewArticleTonnes, NewCorrection, NewPurchase, NewRate, NewSale, StoreError};

/// Where a batch's rows come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// BI purchase volume.
    Purchases,
    /// SAP corrections to the purchase volume.
    Corrections,
    /// All sales.
    Sales,
    /// Sales from customer subscription orders.
    Autoship,
    /// Tonnes sold per article, for one supplier.
    ArticleTonnes,
    /// Monthly exchange rates.
    Rates,
}

impl Source {
    /// Every source, in a fixed order.
    pub const ALL: [Self; 6] = [
        Self::Purchases,
        Self::Corrections,
        Self::Sales,
        Self::Autoship,
        Self::ArticleTonnes,
        Self::Rates,
    ];

    /// The stored name, such as `article_tonnes`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Purchases => "purchases",
            Self::Corrections => "corrections",
            Self::Sales => "sales",
            Self::Autoship => "autoship",
            Self::ArticleTonnes => "article_tonnes",
            Self::Rates => "rates",
        }
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Source {
    type Err = StoreError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|source| source.as_str() == text)
            .ok_or_else(|| StoreError::UnknownSource(text.to_owned()))
    }
}

/// A stored batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BatchId(pub(crate) i64);

impl BatchId {
    /// The number the store gave it.
    pub fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for BatchId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// The rows of a batch; the variant names the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchRows {
    /// BI purchase volume.
    Purchases(Vec<NewPurchase>),
    /// SAP corrections.
    Corrections(Vec<NewCorrection>),
    /// Sales; `autoship` for the subscription-order export.
    Sales {
        /// Whether these are autoship sales.
        autoship: bool,
        /// The rows.
        rows: Vec<NewSale>,
    },
    /// One supplier's tonnes per article.
    ArticleTonnes {
        /// The supplier the sheet belongs to.
        supplier: SupplierId,
        /// The rows.
        rows: Vec<NewArticleTonnes>,
    },
    /// Exchange rates.
    Rates(Vec<NewRate>),
}

impl BatchRows {
    /// The source the rows come from.
    pub fn source(&self) -> Source {
        match self {
            Self::Purchases(_) => Source::Purchases,
            Self::Corrections(_) => Source::Corrections,
            Self::Sales {
                autoship: false, ..
            } => Source::Sales,
            Self::Sales { autoship: true, .. } => Source::Autoship,
            Self::ArticleTonnes { .. } => Source::ArticleTonnes,
            Self::Rates(_) => Source::Rates,
        }
    }

    /// What a later batch must share to replace this one's months: the
    /// supplier for article tonnes, otherwise nothing.
    pub(crate) fn scope(&self) -> String {
        match self {
            Self::ArticleTonnes { supplier, .. } => supplier.to_string(),
            _ => String::new(),
        }
    }

    /// The number of rows.
    pub fn len(&self) -> usize {
        match self {
            Self::Purchases(rows) => rows.len(),
            Self::Corrections(rows) => rows.len(),
            Self::Sales { rows, .. } => rows.len(),
            Self::ArticleTonnes { rows, .. } => rows.len(),
            Self::Rates(rows) => rows.len(),
        }
    }

    /// Whether there are no rows.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The months the rows cover; an article row covers every month its
    /// range touches.
    pub fn months(&self) -> Result<BTreeSet<Month>, CoreError> {
        let mut months = BTreeSet::new();
        match self {
            Self::Purchases(rows) => months.extend(rows.iter().map(|row| row.month)),
            Self::Corrections(rows) => months.extend(rows.iter().map(|row| row.month)),
            Self::Sales { rows, .. } => months.extend(rows.iter().map(|row| row.month)),
            Self::Rates(rows) => months.extend(rows.iter().map(|row| row.month)),
            Self::ArticleTonnes { rows, .. } => {
                for row in rows {
                    for part in row.period.months()? {
                        months.insert(Month::containing(part.start()));
                    }
                }
            }
        }
        Ok(months)
    }
}

/// A parsed import, ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBatch {
    /// The file it was read from, for the record.
    pub file: String,
    /// The sheet it was read from.
    pub sheet: String,
    /// The rows.
    pub rows: BatchRows,
}

/// What storing a batch did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchReceipt {
    /// The new batch.
    pub id: BatchId,
    /// The months it covers, earliest first.
    pub months: Vec<Month>,
    /// Its rows.
    pub rows: usize,
    /// Earlier batches of the same source that lost months to it.
    pub replaced: Vec<BatchId>,
}

/// A stored batch and what became of its months.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchSummary {
    /// The batch.
    pub id: BatchId,
    /// Its source.
    pub source: Source,
    /// The supplier, for sources imported per supplier.
    pub scope: Option<String>,
    /// The file it was read from.
    pub file: String,
    /// The sheet it was read from.
    pub sheet: String,
    /// Its rows.
    pub rows: usize,
    /// The months it covers, earliest first.
    pub months: Vec<Month>,
    /// Its months that a later batch replaced, with the batch replacing each.
    pub replaced_by: Vec<(Month, BatchId)>,
    /// Who imported it.
    pub created_by: String,
    /// When.
    pub created_at: Timestamp,
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use jiff::civil::date;
    use rust_decimal::Decimal;
    use soda_core::{Period, SupplierName, Tonnes};

    use super::*;

    #[test]
    fn test_source_names_round_trip() -> Result<()> {
        for source in Source::ALL {
            assert_eq!(source.as_str().parse::<Source>()?, source);
            assert_eq!(source.to_string(), source.as_str());
        }
        assert_eq!(
            "invoices".parse::<Source>(),
            Err(StoreError::UnknownSource("invoices".to_owned()))
        );
        Ok(())
    }

    #[test]
    fn test_batch_id_display() {
        assert_eq!(BatchId(7).to_string(), "#7");
        assert_eq!(BatchId(7).get(), 7);
    }

    #[test]
    fn test_article_rows_cover_every_month_of_their_range() -> Result<()> {
        let supplier = SupplierId::new(
            SupplierName::new("Acme")?,
            soda_core::Contractor::new("Retail AG")?,
        );
        let rows = BatchRows::ArticleTonnes {
            supplier: supplier.clone(),
            rows: vec![NewArticleTonnes {
                sheet_row: 6,
                period: Period::new(date(2026, 1, 15), date(2026, 3, 2))?,
                article: "1".to_owned(),
                name: None,
                nominal_grams: Decimal::ONE,
                quantity: Decimal::ONE,
                tonnes: Tonnes::new(Decimal::ONE),
            }],
        };
        let months: Vec<String> = rows.months()?.iter().map(ToString::to_string).collect();
        assert_eq!(months, ["2026-01", "2026-02", "2026-03"]);
        assert_eq!(rows.source(), Source::ArticleTonnes);
        assert_eq!(rows.scope(), supplier.to_string());
        assert_eq!((rows.len(), rows.is_empty()), (1, false));
        Ok(())
    }

    #[test]
    fn test_sales_rows_name_their_source() {
        let rows = |autoship| BatchRows::Sales {
            autoship,
            rows: Vec::new(),
        };
        assert_eq!(rows(false).source(), Source::Sales);
        assert_eq!(rows(true).source(), Source::Autoship);
        assert!(rows(true).is_empty());
        assert_eq!(rows(true).scope(), "");
    }
}
