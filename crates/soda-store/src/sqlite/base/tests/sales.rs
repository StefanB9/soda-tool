//! Sales bases, article tonnes and supplier figures.

use super::*;

#[tokio::test]
async fn test_sales_follow_the_mapping_and_the_country_filter() -> Result<()> {
    within(async {
        let store = with_contractors().await?;
        store
            .set_mapping(&[
                MappingEntry {
                    main_supplier: MainSupplierId::new("30")?,
                    supplier: SupplierName::new("Acme")?,
                    owner: Owner::PurchasingOrg(PurchasingOrg::new("ORG1")?),
                },
                MappingEntry {
                    main_supplier: MainSupplierId::new("31")?,
                    supplier: SupplierName::new("Acme")?,
                    owner: Owner::Contractor(Contractor::new("Retail AG")?),
                },
                MappingEntry {
                    main_supplier: MainSupplierId::new("32")?,
                    supplier: SupplierName::new("Acme")?,
                    owner: Owner::PurchasingOrg(PurchasingOrg::new("ORG2")?),
                },
            ])
            .await?;
        store
            .record_batch(&batch(BatchRows::Sales {
                autoship: false,
                rows: vec![
                    sale("2026-01", "30", "DE", "100")?,
                    sale("2026-01", "31", "AT", "10")?,
                    sale("2026-01", "32", "DE", "1000")?,
                    sale("2026-02", "40", "DE", "5")?,
                ],
            }))
            .await?;
        store
            .record_batch(&batch(BatchRows::Sales {
                autoship: true,
                rows: vec![sale("2026-01", "30", "DE", "3")?],
            }))
            .await?;
        let germany = Scope::new(
            acme()?,
            BaseKind::Sales,
            Filter::all(),
            Filter::include("country", [Country::from_code("DE")?])?,
        )?;
        let report = store
            .base_series(
                &germany,
                Measure::Value,
                q1()?,
                currency("EUR")?,
                BaseSource::Imported,
            )
            .await?;
        assert_eq!(
            values(&report),
            vec![("2026-01-01".to_owned(), "100".to_owned())]
        );
        assert_eq!(
            reasons(&report),
            vec![Reason::Unmapped(MainSupplierId::new("40")?)]
        );
        let autoship = store
            .base_series(
                &scope(BaseKind::AutoshipSales)?,
                Measure::Value,
                q1()?,
                currency("EUR")?,
                BaseSource::Imported,
            )
            .await?;
        assert_eq!(
            values(&autoship),
            vec![("2026-01-01".to_owned(), "3".to_owned())]
        );
        let in_usd = store
            .base_series(
                &scope(BaseKind::AutoshipSales)?,
                Measure::Value,
                q1()?,
                currency("USD")?,
                BaseSource::Imported,
            )
            .await?;
        assert_eq!(
            reasons(&in_usd),
            vec![Reason::OtherCurrency(currency("EUR")?)]
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn test_sales_tonnes_come_from_article_rows() -> Result<()> {
    within(async {
        let store = with_contractors().await?;
        let article = |start, end, tonnes: &str| -> Result<NewArticleTonnes> {
            Ok(NewArticleTonnes {
                sheet_row: 6,
                period: Period::new(start, end)?,
                article: "1".to_owned(),
                name: None,
                nominal_grams: Decimal::from(1_000),
                quantity: Decimal::from(1_000),
                tonnes: Tonnes::new(dec(tonnes)?),
            })
        };
        store
            .record_batch(&batch(BatchRows::ArticleTonnes {
                supplier: acme()?,
                rows: vec![
                    article(date(2025, 1, 1), date(2025, 3, 31), "1.5")?,
                    article(date(2026, 1, 1), date(2026, 3, 31), "2")?,
                    article(date(2026, 1, 1), date(2026, 3, 31), "0.25")?,
                ],
            }))
            .await?;
        let report = store
            .base_series(
                &scope(BaseKind::Sales)?,
                Measure::Tonnes,
                q1()?,
                currency("EUR")?,
                BaseSource::Imported,
            )
            .await?;
        assert_eq!(report.series.total(Measure::Tonnes)?, dec("2.25")?);
        assert_eq!(report.series.buckets().len(), 1);
        match store
            .base_series(
                &scope(BaseKind::Purchases)?,
                Measure::Tonnes,
                q1()?,
                currency("EUR")?,
                BaseSource::Imported,
            )
            .await
        {
            Err(error) => assert_eq!(
                error.downcast_ref::<StoreError>(),
                Some(&StoreError::NoTonnes(BaseKind::Purchases))
            ),
            Ok(report) => bail!("purchases have no tonnes, got {report:?}"),
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn test_figures_serve_product_group_bases() -> Result<()> {
    within(async {
        let store = with_contractors().await?;
        let figure = |group: &str, start, end, eur: Option<&str>| -> Result<NewFigure> {
            Ok(NewFigure {
                supplier: acme()?,
                base: BaseKind::Sales,
                product_group: Some(ProductGroup::new(group)?),
                period: Period::new(start, end)?,
                value: eur
                    .map(|v| Ok::<_, anyhow::Error>(Money::new(dec(v)?, currency("EUR")?)))
                    .transpose()?,
                tonnes: Some(Tonnes::new(Decimal::ONE)),
                note: "report".to_owned(),
            })
        };
        store
            .enter_figure(&figure(
                "Dry",
                date(2026, 1, 1),
                date(2026, 1, 31),
                Some("100"),
            )?)
            .await?;
        store
            .enter_figure(&figure("Dry", date(2026, 2, 1), date(2026, 2, 28), None)?)
            .await?;
        store
            .enter_figure(&figure(
                "Wet",
                date(2026, 1, 1),
                date(2026, 1, 31),
                Some("40"),
            )?)
            .await?;
        store
            .record_batch(&batch(BatchRows::Sales {
                autoship: false,
                rows: vec![sale("2026-01", "30", "DE", "5")?],
            }))
            .await?;
        let dry = Scope::new(
            acme()?,
            BaseKind::Sales,
            Filter::include("product group", [ProductGroup::new("Dry")?])?,
            Filter::all(),
        )?;
        let report = store
            .base_series(
                &dry,
                Measure::Value,
                q1()?,
                currency("EUR")?,
                BaseSource::Figures,
            )
            .await?;
        assert_eq!(
            values(&report),
            vec![("2026-01-01".to_owned(), "100".to_owned())]
        );
        assert_eq!(reasons(&report), vec![Reason::NotMeasured]);
        let all = store
            .base_series(
                &scope(BaseKind::Sales)?,
                Measure::Value,
                q1()?,
                currency("EUR")?,
                BaseSource::Figures,
            )
            .await?;
        assert_eq!(
            values(&all),
            vec![("2026-01-01".to_owned(), "140".to_owned())]
        );
        Ok(())
    })
    .await
}
