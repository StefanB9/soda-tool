//! Hand-entered data: the main-supplier mapping, supplier-report figures and
//! adjustments to imported bases.

use std::fmt;

use jiff::Timestamp;
use rust_decimal::Decimal;
use soda_core::{
    BaseKind, Currency, MainSupplierId, Money, Month, Owner, Period, ProductGroup, RateStatus,
    SupplierId, SupplierName, Tonnes, VendorNo,
};

use crate::BatchId;

/// One main supplier and the supplier it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappingEntry {
    /// The main supplier, as sales data names it.
    pub main_supplier: MainSupplierId,
    /// Supplier (manual).
    pub supplier: SupplierName,
    /// The contractor, directly or by purchasing org.
    pub owner: Owner,
}

/// A figure from a supplier report: a base over some days, entered by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFigure {
    /// The supplier reporting it.
    pub supplier: SupplierId,
    /// What the figure measures: purchases, sales or autoship sales.
    pub base: BaseKind,
    /// The product group, if the figure is for one.
    pub product_group: Option<ProductGroup>,
    /// The days it covers.
    pub period: Period,
    /// The value, if reported.
    pub value: Option<Money>,
    /// The weight, if reported.
    pub tonnes: Option<Tonnes>,
    /// Where it comes from, such as the report's name.
    pub note: String,
}

/// A stored figure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FigureId(pub(crate) i64);

impl FigureId {
    /// The number the store gave it.
    pub fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for FigureId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "F{}", self.0)
    }
}

/// A current figure and who entered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Figure {
    /// The figure.
    pub id: FigureId,
    /// What was entered.
    pub figure: NewFigure,
    /// Who entered it.
    pub created_by: String,
    /// When.
    pub created_at: Timestamp,
}

/// A manual adjustment to an imported base in one month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAdjustment {
    /// The supplier.
    pub supplier: SupplierId,
    /// The base adjusted.
    pub base: BaseKind,
    /// The vendor, for purchase adjustments that belong to one.
    pub vendor: Option<VendorNo>,
    /// The month.
    pub month: Month,
    /// The amount added; negative to reduce.
    pub amount: Money,
    /// Why.
    pub note: String,
}

/// A stored adjustment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AdjustmentId(pub(crate) i64);

impl AdjustmentId {
    /// The adjustment the store numbered `number`, as a user names it.
    pub fn new(number: i64) -> Self {
        Self(number)
    }

    /// The number the store gave it.
    pub fn get(self) -> i64 {
        self.0
    }
}

impl fmt::Display for AdjustmentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "A{}", self.0)
    }
}

/// A current adjustment and who entered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adjustment {
    /// The adjustment.
    pub id: AdjustmentId,
    /// What was entered.
    pub adjustment: NewAdjustment,
    /// Who entered it.
    pub created_by: String,
    /// When.
    pub created_at: Timestamp,
}

/// A month's rate of a currency as currently known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRate {
    /// The month.
    pub month: Month,
    /// The foreign currency.
    pub currency: Currency,
    /// Units per euro.
    pub rate: Decimal,
    /// Provisional or final.
    pub status: RateStatus,
    /// The batch it came from.
    pub batch: BatchId,
}

/// The stored name of a base kind.
pub(crate) fn base_name(base: BaseKind) -> &'static str {
    match base {
        BaseKind::Purchases => "purchases",
        BaseKind::Sales => "sales",
        BaseKind::AutoshipSales => "autoship",
    }
}

/// A base kind from its stored name.
pub(crate) fn base_kind(name: &str) -> Option<BaseKind> {
    [
        BaseKind::Purchases,
        BaseKind::Sales,
        BaseKind::AutoshipSales,
    ]
    .into_iter()
    .find(|&base| base_name(base) == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base_names_round_trip() {
        for base in [
            BaseKind::Purchases,
            BaseKind::Sales,
            BaseKind::AutoshipSales,
        ] {
            assert_eq!(base_kind(base_name(base)), Some(base));
        }
        assert_eq!(base_kind("invoices"), None);
    }

    #[test]
    fn test_manual_ids_display() {
        assert_eq!(FigureId(3).to_string(), "F3");
        assert_eq!(AdjustmentId(4).to_string(), "A4");
        assert_eq!((FigureId(3).get(), AdjustmentId(4).get()), (3, 4));
        assert_eq!(AdjustmentId::new(4), AdjustmentId(4));
    }
}
