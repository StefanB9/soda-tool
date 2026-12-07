//! End to end: synthetic workbooks through the commands into the store, a
//! base series out, and an M1 condition calculated on it.

use anyhow::Result;
use jiff::civil::date;
use rust_decimal::Decimal;
use soda_core::{
    BaseKind, BaseSpec, Condition, ConditionId, ConditionKind, Contractor, Currency, Driver,
    Figures, Filter, Measure, Period, Rate, Schedule, Scope, SupplierId, SupplierName, TierPoint,
    TierRule,
};
use soda_store::{BaseSource, Repository};

use crate::commands::test_support::{
    Cell::{N, T},
    MemoryFiles, files, purchase_workbook, soda, store, within, xlsx,
};

fn workbooks() -> Result<MemoryFiles> {
    let purchases = purchase_workbook(&[
        (1.0, "1000", "200001", "Acme", 400_000.0),
        (2.0, "1000", "200001", "Acme", 650_000.0),
        (2.0, "1000", "300001", "Other", 9_999.0),
    ])?;
    let corrections = xlsx(&[(
        "PV Corrections",
        &[
            &[
                T("Calendar year"),
                T("Posting period"),
                T("Company code"),
                T("Vendor"),
                T("Document currency"),
                T("Amount in document currency (CORR)"),
                T("Amount in local currency EUR (CORR)"),
                T("Kategorie"),
            ],
            &[
                N(2026.0),
                N(2.0),
                T("1000"),
                T("200001"),
                T("EUR"),
                N(-50_000.0),
                N(-50_000.0),
                T("Einkaufsvolumen"),
            ],
        ],
    )])?;
    Ok(files(vec![
        ("ekv.xlsx", purchases),
        ("corr.xlsx", corrections),
    ]))
}

/// 1 % from zero, 2 % retroactively from one million.
fn bonus(supplier: SupplierId, scope: Scope, year: Period, eur: Currency) -> Result<Condition> {
    let base = BaseSpec::new(scope, Measure::Value);
    let schedule = Schedule::new(
        TierRule::Retroactive,
        vec![
            TierPoint::new(Decimal::ZERO, Rate::from_percent(Decimal::ONE)?),
            TierPoint::new(Decimal::from(1_000_000), Rate::from_percent(Decimal::TWO)?),
        ],
    )?;
    let kind = ConditionKind::Rated {
        driver: Driver::Volume(base.clone()),
        payout: base,
        schedule,
    };
    Ok(Condition::new(
        ConditionId::new("ACME-2026-BONUS")?,
        supplier,
        year,
        eur,
        kind,
    )?)
}

#[tokio::test]
async fn test_imported_purchases_and_corrections_calculate_a_bonus() -> Result<()> {
    within(async {
        let (store, files) = (store().await?, workbooks()?);
        soda(&store, &files, &["contractor", "1000", "Retail AG", "ORG1"]).await?;
        soda(&store, &files, &["import", "purchases", "ekv.xlsx"]).await?;
        soda(&store, &files, &["import", "corrections", "corr.xlsx"]).await?;

        let supplier = SupplierId::new(SupplierName::new("Acme")?, Contractor::new("Retail AG")?);
        let year = Period::new(date(2026, 1, 1), date(2026, 12, 31))?;
        let eur = Currency::from_code("EUR")?;
        let scope = Scope::new(
            supplier.clone(),
            BaseKind::Purchases,
            Filter::all(),
            Filter::all(),
        )?;
        let report = store
            .base_series(&scope, Measure::Value, year, eur, BaseSource::Imported)
            .await?;
        assert_eq!(report.unusable, Vec::new());

        let condition = bonus(supplier, scope, year, eur)?;
        let outcome = condition.calculate(&Figures::new(report.series.clone(), report.series))?;
        // 400k + 650k - 50k = 1m: the second tier, 2 % retroactively.
        assert_eq!(outcome.driver(), Decimal::from(1_000_000));
        assert_eq!(outcome.amount().amount(), Decimal::from(20_000));
        Ok(())
    })
    .await
}
