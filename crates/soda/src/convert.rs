//! Parsed import rows into the store's row types.

use anyhow::{Context, Result, bail};
use jiff::civil::Date;
use soda_core::{Money, Period};
use soda_import::{ArticleRow, CorrectionRow, MappingRow, PurchaseRow, RateRow, SalesRow};
use soda_store::{MappingEntry, NewArticleTonnes, NewCorrection, NewPurchase, NewRate, NewSale};

/// Purchase rows for the store.
pub(crate) fn purchases(rows: Vec<PurchaseRow>) -> Vec<NewPurchase> {
    rows.into_iter()
        .map(|row| NewPurchase {
            sheet_row: row.row,
            month: row.month,
            company_code: row.company_code,
            vendor: row.vendor,
            vendor_name: row.vendor_name,
            supplier: row.supplier,
            manufacturer: row.manufacturer,
            purchasing_org: row.purchasing_org,
            document: Money::new(row.document_amount, row.document_currency),
            local_eur: row.local_amount,
        })
        .collect()
}

/// Correction rows for the store.
pub(crate) fn corrections(rows: Vec<CorrectionRow>) -> Vec<NewCorrection> {
    rows.into_iter()
        .map(|row| NewCorrection {
            sheet_row: row.row,
            month: row.month,
            company_code: row.company_code,
            vendor: row.vendor,
            document: Money::new(row.document_amount, row.document_currency),
            local_eur: row.local_amount,
            category: row.category,
            account: row.account,
            document_number: row.document_number,
            text: row.text,
        })
        .collect()
}

/// Sales rows for the store.
pub(crate) fn sales(rows: Vec<SalesRow>) -> Vec<NewSale> {
    rows.into_iter()
        .map(|row| NewSale {
            sheet_row: row.row,
            month: row.month,
            main_supplier: row.main_supplier,
            main_supplier_name: row.main_supplier_name,
            country: row.country,
            net_sales_eur: row.net_sales,
            weight_kg: row.weight_kg,
        })
        .collect()
}

/// Rate rows for the store.
pub(crate) fn rates(rows: Vec<RateRow>) -> Vec<NewRate> {
    rows.into_iter()
        .map(|row| NewRate {
            sheet_row: row.row,
            month: row.month,
            currency: row.currency,
            rate: row.rate,
            status: row.status,
        })
        .collect()
}

/// Mapping rows for the store.
pub(crate) fn mapping(rows: Vec<MappingRow>) -> Vec<MappingEntry> {
    rows.into_iter()
        .map(|row| MappingEntry {
            main_supplier: row.main_supplier,
            supplier: row.supplier,
            owner: row.owner,
        })
        .collect()
}

/// Article rows for the store. The sheet gives one quantity per year, each
/// for the same days of the year; `range` names those days in any one year.
pub(crate) fn articles(rows: Vec<ArticleRow>, range: Period) -> Result<Vec<NewArticleTonnes>> {
    if range.start().year() != range.end().year() {
        bail!("the article date range must lie in one calendar year, not {range}");
    }
    rows.into_iter()
        .map(|row| {
            Ok(NewArticleTonnes {
                sheet_row: row.row,
                period: range_in_year(range, row.year)?,
                tonnes: row
                    .tonnes()
                    .with_context(|| format!("row {}: weight too large", row.row))?,
                article: row.article,
                name: row.name,
                nominal_grams: row.nominal_grams,
                quantity: row.quantity,
            })
        })
        .collect()
}

/// The same days in `year`; a 29 February becomes the 28th.
pub(crate) fn range_in_year(range: Period, year: i16) -> Result<Period> {
    let moved = |day: Date| -> Result<Date> {
        let last = Date::new(year, day.month(), 1)
            .with_context(|| format!("year {year} out of range"))?
            .last_of_month()
            .day();
        Date::new(year, day.month(), day.day().min(last))
            .with_context(|| format!("year {year} out of range"))
    };
    Ok(Period::new(moved(range.start())?, moved(range.end())?)?)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use jiff::civil::date;
    use proptest::prelude::*;
    use rust_decimal::Decimal;
    use soda_core::{
        CompanyCode, Currency, MainSupplierId, Month, Owner, Period, PurchasingOrg, RateStatus,
        SupplierName, VendorNo,
    };
    use soda_import::{ArticleRow, MappingRow, PurchaseRow, RateRow};

    use super::*;

    #[test]
    fn test_purchases_keep_both_amounts() -> Result<()> {
        let rows = purchases(vec![PurchaseRow {
            row: 7,
            month: Month::new(2026, 1)?,
            company_code: CompanyCode::new("1000")?,
            vendor: VendorNo::new("200001")?,
            vendor_name: Some("Acme GmbH".to_owned()),
            supplier: SupplierName::new("Acme")?,
            manufacturer: None,
            purchasing_org: PurchasingOrg::new("ORG1")?,
            document_currency: Currency::from_code("USD")?,
            document_amount: Decimal::from(220),
            local_amount: Decimal::from(200),
        }]);
        let row = rows.first().ok_or_else(|| anyhow::anyhow!("no row"))?;
        assert_eq!(row.sheet_row, 7);
        assert_eq!(row.document.amount(), Decimal::from(220));
        assert_eq!(row.document.currency().code(), "USD");
        assert_eq!(row.local_eur, Decimal::from(200));
        Ok(())
    }

    #[test]
    fn test_corrections_and_sales_carry_over() -> Result<()> {
        let corrections = corrections(vec![soda_import::CorrectionRow {
            row: 3,
            month: Month::new(2026, 2)?,
            company_code: CompanyCode::new("1000")?,
            vendor: VendorNo::new("200001")?,
            document_currency: Currency::from_code("EUR")?,
            document_amount: Decimal::from(-5),
            local_amount: Decimal::from(-5),
            category: "Einkaufsvolumen".to_owned(),
            account: None,
            document_number: Some("5100000001".to_owned()),
            text: None,
        }]);
        assert_eq!(
            corrections.first().map(|c| (c.sheet_row, c.local_eur)),
            Some((3, Decimal::from(-5)))
        );
        let sales = sales(vec![soda_import::SalesRow {
            row: 9,
            month: Month::new(2026, 1)?,
            main_supplier: MainSupplierId::new("30")?,
            main_supplier_name: None,
            country: soda_core::Country::from_code("DE")?,
            net_sales: Decimal::from(10),
            weight_kg: Some(Decimal::ONE),
        }]);
        assert_eq!(
            sales.first().map(|s| (s.sheet_row, s.net_sales_eur)),
            Some((9, Decimal::from(10)))
        );
        Ok(())
    }
    #[test]
    fn test_rates_and_mapping_carry_over() -> Result<()> {
        let rates = rates(vec![RateRow {
            row: 4,
            month: Month::new(2026, 1)?,
            currency: Currency::from_code("GBP")?,
            rate: Decimal::ONE,
            status: RateStatus::Final,
        }]);
        assert_eq!(
            rates.first().map(|r| (r.sheet_row, r.status)),
            Some((4, RateStatus::Final))
        );
        let owner = Owner::PurchasingOrg(PurchasingOrg::new("ORG1")?);
        let entries = mapping(vec![MappingRow {
            row: 2,
            main_supplier: MainSupplierId::new("30")?,
            supplier: SupplierName::new("Acme")?,
            owner: owner.clone(),
        }]);
        assert_eq!(entries.first().map(|e| e.owner.clone()), Some(owner));
        Ok(())
    }

    #[test]
    fn test_articles_take_the_range_into_each_row_year() -> Result<()> {
        let row = |year| ArticleRow {
            row: 6,
            article: "1".to_owned(),
            name: None,
            nominal_grams: Decimal::from(500),
            year,
            quantity: Decimal::from(4_000),
        };
        let range = Period::new(date(2026, 1, 1), date(2026, 11, 30))?;
        let rows = articles(vec![row(2025), row(2026)], range)?;
        let periods: Vec<Period> = rows.iter().map(|r| r.period).collect();
        assert_eq!(
            periods,
            vec![Period::new(date(2025, 1, 1), date(2025, 11, 30))?, range]
        );
        assert_eq!(
            rows.first().map(|r| r.tonnes.value()),
            Some(Decimal::from(2))
        );
        Ok(())
    }

    #[test]
    fn test_article_range_must_lie_in_one_year() -> Result<()> {
        let range = Period::new(date(2025, 12, 1), date(2026, 1, 31))?;
        match articles(Vec::new(), range) {
            Err(error) => assert!(error.to_string().contains("one calendar year")),
            Ok(rows) => bail!("expected a refusal, got {rows:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_range_in_year_clamps_the_leap_day() -> Result<()> {
        let range = Period::new(date(2024, 1, 1), date(2024, 2, 29))?;
        assert_eq!(
            range_in_year(range, 2025)?,
            Period::new(date(2025, 1, 1), date(2025, 2, 28))?
        );
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_range_in_year_keeps_month_and_day(
            year in 2000i16..2100, target in 2000i16..2100, start in 0i32..365, length in 0i32..365
        ) {
            let first = date(year, 1, 1);
            let start_day = first.checked_add(jiff::Span::new().days(start)).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let end_day = start_day.checked_add(jiff::Span::new().days(length)).map_err(|e| TestCaseError::fail(e.to_string()))?;
            // Clamped to 31 December, so every case stays in one year and none is discarded.
            let end_day = end_day.min(date(year, 12, 31));
            let range = Period::new(start_day, end_day).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let moved = range_in_year(range, target).map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(moved.start().year(), target);
            prop_assert_eq!(moved.end().year(), target);
            prop_assert_eq!(moved.start().month(), start_day.month());
            prop_assert_eq!(moved.end().month(), end_day.month());
            prop_assert!(moved.start().day() == start_day.day() || (start_day.month() == 2 && start_day.day() == 29));
            prop_assert!(moved.end().day() == end_day.day() || (end_day.month() == 2 && end_day.day() == 29));
        }
    }
}
