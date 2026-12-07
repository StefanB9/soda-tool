//! Helpers and fixtures shared by the unit tests.

use anyhow::Result;
use jiff::civil::Date;
use proptest::test_runner::TestCaseError;
use rust_decimal::Decimal;

use crate::{
    BaseKind, BaseSeries, Bucket, Contractor, Currency, Filter, Money, Period, Scope, SupplierId,
    SupplierName, Tonnes,
};

/// Runs an `anyhow` property body, reporting its failure as a proptest failure:
/// `?` inside `proptest!` cannot convert an `anyhow::Error`, which is not a
/// `std::error::Error`.
pub(crate) fn property(body: Result<()>) -> Result<(), TestCaseError> {
    body.map_err(|error| TestCaseError::fail(format!("{error:#}")))
}

/// The euro.
pub(crate) fn eur() -> Result<Currency> {
    Ok(Currency::from_code("EUR")?)
}

/// A decimal from text such as `"2.5"`.
pub(crate) fn dec(text: &str) -> Result<Decimal> {
    Ok(text.parse()?)
}

/// An amount in euros from text.
pub(crate) fn euros(text: &str) -> Result<Money> {
    Ok(Money::new(dec(text)?, eur()?))
}

/// A calendar year.
pub(crate) fn year(year: i16) -> Result<Period> {
    Ok(Period::new(
        Date::new(year, 1, 1)?,
        Date::new(year, 12, 31)?,
    )?)
}

/// A calendar month.
pub(crate) fn month(year: i16, month: i8) -> Result<Period> {
    let start = Date::new(year, month, 1)?;
    Ok(Period::new(start, start.last_of_month())?)
}

/// A series in euros with one bucket per listed `(month, value, tonnes)`.
pub(crate) fn monthly(in_year: i16, months: &[(i8, i64, i64)]) -> Result<BaseSeries> {
    let buckets = months
        .iter()
        .map(|&(m, value, tonnes)| {
            Ok(Bucket::new(
                month(in_year, m)?,
                Money::new(Decimal::from(value), eur()?),
                Tonnes::new(Decimal::from(tonnes)),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(BaseSeries::new(eur()?, buckets)?)
}

/// Supplier 4711 under contractor Retail AG.
pub(crate) fn supplier() -> Result<SupplierId> {
    supplier_named("4711")
}

/// All of supplier 4711's lines of one kind.
pub(crate) fn scope(base: BaseKind) -> Result<Scope> {
    Ok(Scope::new(supplier()?, base, Filter::all(), Filter::all())?)
}

/// A supplier with the given name under contractor Retail AG.
pub(crate) fn supplier_named(name: &str) -> Result<SupplierId> {
    Ok(SupplierId::new(
        SupplierName::new(name)?,
        Contractor::new("Retail AG")?,
    ))
}
