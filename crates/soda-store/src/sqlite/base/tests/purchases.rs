//! Purchase bases: corrections, adjustments, currencies, replaced months.

use super::*;

#[tokio::test]
async fn test_purchases_add_corrections_and_adjustments_in_euros() -> Result<()> {
    within(async {
        let store = with_contractors().await?;
        let mut other_contractor = purchase("2026-01", "Acme", "200009", ("EUR", "1000"), "1000")?;
        other_contractor.company_code = CompanyCode::new("2000")?;
        store
            .record_batch(&batch(BatchRows::Purchases(vec![
                purchase("2026-01", "Acme", "200001", ("EUR", "100"), "100")?,
                purchase("2026-01", "Acme", "200002", ("USD", "220"), "200")?,
                purchase("2026-02", "Acme", "200001", ("EUR", "50"), "50")?,
                purchase("2026-02", "Other", "300001", ("EUR", "999"), "999")?,
                other_contractor,
            ])))
            .await?;
        store
            .record_batch(&batch(BatchRows::Corrections(vec![
                correction("2026-02", "200001", "-5")?,
                correction("2026-02", "300001", "-7")?,
                correction("2026-03", "999999", "-9")?,
            ])))
            .await?;
        store
            .add_adjustment(
                &NewAdjustment {
                    supplier: acme()?,
                    base: BaseKind::Purchases,
                    vendor: None,
                    month: month("2026-03")?,
                    amount: Money::new(dec("12.5")?, currency("EUR")?),
                    note: "missing credit note".to_owned(),
                },
                None,
            )
            .await?;
        let report = store
            .base_series(
                &scope(BaseKind::Purchases)?,
                Measure::Value,
                q1()?,
                currency("EUR")?,
                BaseSource::Imported,
            )
            .await?;
        assert_eq!(
            values(&report),
            [
                ("2026-01-01", "300"),
                ("2026-02-01", "45"),
                ("2026-03-01", "12.5")
            ]
            .map(|(m, v)| (m.to_owned(), v.to_owned()))
        );
        assert_eq!(reasons(&report), Vec::new());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn test_purchases_in_a_document_currency_leave_out_other_currencies() -> Result<()> {
    within(async {
        let store = with_contractors().await?;
        store
            .record_batch(&batch(BatchRows::Purchases(vec![
                purchase("2026-01", "Acme", "200001", ("EUR", "100"), "100")?,
                purchase("2026-01", "Acme", "200002", ("USD", "220"), "200")?,
            ])))
            .await?;
        let report = store
            .base_series(
                &scope(BaseKind::Purchases)?,
                Measure::Value,
                q1()?,
                currency("USD")?,
                BaseSource::Imported,
            )
            .await?;
        assert_eq!(
            values(&report),
            vec![("2026-01-01".to_owned(), "220".to_owned())]
        );
        assert_eq!(
            reasons(&report),
            vec![Reason::OtherCurrency(currency("EUR")?)]
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn test_only_current_rows_count() -> Result<()> {
    within(async {
        let store = with_contractors().await?;
        let rows = |amount: &str, months: &[&str]| -> Result<BatchRows> {
            months
                .iter()
                .map(|m| purchase(m, "Acme", "200001", ("EUR", amount), amount))
                .collect::<Result<Vec<_>>>()
                .map(BatchRows::Purchases)
        };
        store
            .record_batch(&batch(rows("10", &["2026-01", "2026-02"])?))
            .await?;
        store.record_batch(&batch(rows("7", &["2026-02"])?)).await?;
        let report = store
            .base_series(
                &scope(BaseKind::Purchases)?,
                Measure::Value,
                q1()?,
                currency("EUR")?,
                BaseSource::Imported,
            )
            .await?;
        assert_eq!(
            values(&report),
            [("2026-01-01", "10"), ("2026-02-01", "7")].map(|(m, v)| (m.to_owned(), v.to_owned()))
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn test_purchases_report_unknown_company_codes_and_respect_the_vendor_filter() -> Result<()> {
    within(async {
        let store = with_contractors().await?;
        let mut unknown = purchase("2026-01", "Acme", "200001", ("EUR", "1"), "1")?;
        unknown.company_code = CompanyCode::new("9999")?;
        store
            .record_batch(&batch(BatchRows::Purchases(vec![
                unknown,
                purchase("2026-01", "Acme", "200001", ("EUR", "10"), "10")?,
                purchase("2026-01", "Acme", "200002", ("EUR", "20"), "20")?,
            ])))
            .await?;
        let vendor_scope = scope(BaseKind::Purchases)?
            .with_vendors(Filter::include("vendor", [VendorNo::new("200002")?])?)?;
        let report = store
            .base_series(
                &vendor_scope,
                Measure::Value,
                q1()?,
                currency("EUR")?,
                BaseSource::Imported,
            )
            .await?;
        assert_eq!(
            values(&report),
            vec![("2026-01-01".to_owned(), "20".to_owned())]
        );
        assert_eq!(
            reasons(&report),
            vec![Reason::UnknownCompanyCode(CompanyCode::new("9999")?)]
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn test_months_reaching_outside_the_period_are_left_out() -> Result<()> {
    within(async {
        let store = with_contractors().await?;
        store
            .record_batch(&batch(BatchRows::Purchases(vec![
                purchase("2026-01", "Acme", "200001", ("EUR", "10"), "10")?,
                purchase("2026-02", "Acme", "200001", ("EUR", "20"), "20")?,
            ])))
            .await?;
        let period = Period::new(date(2026, 1, 1), date(2026, 2, 15))?;
        let report = store
            .base_series(
                &scope(BaseKind::Purchases)?,
                Measure::Value,
                period,
                currency("EUR")?,
                BaseSource::Imported,
            )
            .await?;
        assert_eq!(
            values(&report),
            vec![("2026-01-01".to_owned(), "10".to_owned())]
        );
        assert_eq!(reasons(&report), vec![Reason::CrossesPeriod]);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn test_a_correction_whose_vendor_serves_two_suppliers_is_left_out() -> Result<()> {
    within(async {
        let store = with_contractors().await?;
        store
            .record_batch(&batch(BatchRows::Purchases(vec![
                purchase("2026-01", "Acme", "200001", ("EUR", "100"), "100")?,
                purchase("2026-01", "Other", "200001", ("EUR", "50"), "50")?,
            ])))
            .await?;
        store
            .record_batch(&batch(BatchRows::Corrections(vec![correction(
                "2026-01", "200001", "-5",
            )?])))
            .await?;
        let report = store
            .base_series(
                &scope(BaseKind::Purchases)?,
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
            vec![Reason::AmbiguousVendor(VendorNo::new("200001")?)]
        );
        Ok(())
    })
    .await
}
