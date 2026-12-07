//! Supplier-report figures: superseded, never updated.

use anyhow::{Context, Result};
use jiff::civil::Date;
use soda_core::{Currency, Money, Period, ProductGroup, SupplierId, Tonnes};

use super::{SqliteStore, decimal, parse};
use crate::{
    Clock, Figure, FigureId, NewFigure, StoreError,
    manual::{base_kind, base_name},
};

impl<C: Clock> SqliteStore<C> {
    pub(super) async fn write_figure(&self, figure: &NewFigure) -> Result<FigureId> {
        if figure.value.is_none() && figure.tonnes.is_none() {
            return Err(StoreError::EmptyFigure.into());
        }
        let (by, at) = self.stamp();
        let (supplier, contractor) = (
            figure.supplier.name().as_str(),
            figure.supplier.contractor().as_str(),
        );
        let base = base_name(figure.base);
        let group = figure.product_group.as_ref().map(ProductGroup::as_str);
        let (start, end) = (
            figure.period.start().to_string(),
            figure.period.end().to_string(),
        );
        let amount = figure.value.map(|value| value.amount().to_string());
        let currency = figure.value.map(|value| value.currency().code());
        let tonnes = figure.tonnes.map(|tonnes| tonnes.value().to_string());
        let mut tx = self
            .pool
            .begin()
            .await
            .context("cannot start entering the figure")?;
        let id = sqlx::query_scalar!(
            "INSERT INTO supplier_figure (supplier, contractor, base, product_group, period_start,
                 period_end, amount, currency, tonnes, note, created_by, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS \"id!\"",
            supplier,
            contractor,
            base,
            group,
            start,
            end,
            amount,
            currency,
            tonnes,
            figure.note,
            by,
            at
        )
        .fetch_one(&mut *tx)
        .await
        .context("cannot store the figure")?;
        sqlx::query!(
            "UPDATE supplier_figure SET superseded_by = ?
             WHERE supplier = ? AND contractor = ? AND base = ? AND product_group IS ?
               AND period_start = ? AND period_end = ? AND superseded_by IS NULL AND id <> ?",
            id,
            supplier,
            contractor,
            base,
            group,
            start,
            end,
            id
        )
        .execute(&mut *tx)
        .await
        .context("cannot supersede the earlier figure")?;
        tx.commit()
            .await
            .context("cannot finish entering the figure")?;
        Ok(FigureId(id))
    }

    pub(super) async fn read_figures(&self, supplier: &SupplierId) -> Result<Vec<Figure>> {
        let (name, contractor) = (supplier.name().as_str(), supplier.contractor().as_str());
        let rows = sqlx::query!(
            "SELECT id, base, product_group, period_start, period_end, amount, currency, tonnes,
                 note, created_by, created_at
             FROM supplier_figure
             WHERE supplier = ? AND contractor = ? AND superseded_by IS NULL
             ORDER BY period_start, id",
            name,
            contractor
        )
        .fetch_all(&self.pool)
        .await
        .with_context(|| format!("cannot read the figures of {supplier}"))?;
        rows.into_iter()
            .map(|row| {
                let value = match (row.amount, row.currency) {
                    (Some(amount), Some(currency)) => Some(Money::new(
                        decimal("figure amount", &amount)?,
                        Currency::from_code(&currency)?,
                    )),
                    _ => None,
                };
                Ok(Figure {
                    id: FigureId(row.id),
                    figure: NewFigure {
                        supplier: supplier.clone(),
                        base: base_kind(&row.base).ok_or_else(|| StoreError::Corrupt {
                            what: "base",
                            value: row.base.clone(),
                        })?,
                        product_group: row.product_group.map(ProductGroup::new).transpose()?,
                        period: Period::new(
                            parse::<Date>("date", &row.period_start)?,
                            parse::<Date>("date", &row.period_end)?,
                        )?,
                        value,
                        tonnes: row
                            .tonnes
                            .map(|tonnes| decimal("tonnes", &tonnes).map(Tonnes::new))
                            .transpose()?,
                        note: row.note,
                    },
                    created_by: row.created_by,
                    created_at: parse("time", &row.created_at)?,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use jiff::civil::date;
    use soda_core::{
        BaseKind, Contractor, Currency, Money, Period, ProductGroup, SupplierId, SupplierName,
        Tonnes,
    };

    use super::super::test_support::{dec, store, within};
    use crate::{NewFigure, Repository, StoreError};

    fn acme() -> Result<SupplierId> {
        Ok(SupplierId::new(
            SupplierName::new("Acme")?,
            Contractor::new("Retail AG")?,
        ))
    }

    fn figure(group: Option<&str>, eur: Option<&str>, tonnes: Option<&str>) -> Result<NewFigure> {
        Ok(NewFigure {
            supplier: acme()?,
            base: BaseKind::Sales,
            product_group: group.map(ProductGroup::new).transpose()?,
            period: Period::new(date(2026, 1, 1), date(2026, 3, 31))?,
            value: eur
                .map(|v| Ok::<_, anyhow::Error>(Money::new(dec(v)?, Currency::from_code("EUR")?)))
                .transpose()?,
            tonnes: tonnes
                .map(|t| Ok::<_, anyhow::Error>(Tonnes::new(dec(t)?)))
                .transpose()?,
            note: "Q1 report".to_owned(),
        })
    }

    #[tokio::test]
    async fn test_a_figure_supersedes_the_same_key_only() -> Result<()> {
        within(async {
            let store = store().await?;
            store
                .enter_figure(&figure(Some("Dry"), Some("100"), None)?)
                .await?;
            let wet = store
                .enter_figure(&figure(Some("Wet"), Some("50"), Some("2"))?)
                .await?;
            let dry = store
                .enter_figure(&figure(Some("Dry"), Some("120"), None)?)
                .await?;
            let current = store.figures(&acme()?).await?;
            let ids: Vec<_> = current.iter().map(|f| f.id).collect();
            assert_eq!(ids, vec![wet, dry]);
            assert_eq!(
                current.last().map(|f| f.figure.clone()),
                Some(figure(Some("Dry"), Some("120"), None)?)
            );
            assert_eq!(
                current.first().map(|f| f.created_by.as_str()),
                Some("tester")
            );
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_a_figure_needs_a_value_or_tonnes() -> Result<()> {
        within(async {
            let store = store().await?;
            match store.enter_figure(&figure(None, None, None)?).await {
                Err(error) => assert_eq!(
                    error.downcast_ref::<StoreError>(),
                    Some(&StoreError::EmptyFigure)
                ),
                Ok(id) => bail!("expected a refusal, got {id}"),
            }
            Ok(())
        })
        .await
    }
}
