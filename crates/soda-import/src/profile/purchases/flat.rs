//! The flat layout: one row per vendor, currency and month.

use soda_core::{CompanyCode, Currency, PurchasingOrg, SupplierName, VendorNo};

use super::{
    COLUMNS, COMPANY, CURRENCY, DOCUMENT, LOCAL, MANUFACTURER, ORG, PERIOD, PurchaseRow, SUPPLIER,
    VENDOR, VENDOR_NAME, YEAR,
};
use crate::{ImportError, Sheet, reader::Reader};

/// A flat purchase export.
pub(super) fn read(sheet: &Sheet) -> Result<Vec<PurchaseRow>, ImportError> {
    let mut reader = Reader::new(sheet, &COLUMNS)?;
    let data_rows = reader.data_rows(&COLUMNS);
    let mut rows = Vec::with_capacity(data_rows.len());
    for row in data_rows {
        if reader.is_blank(row, &[&DOCUMENT, &LOCAL]) {
            // A currency without postings that month: BI lists it, empty.
            continue;
        }
        let month = reader.month(row, &YEAR, &PERIOD);
        let company_code = reader.text(row, &COMPANY, CompanyCode::new);
        let vendor = reader.text(row, &VENDOR, VendorNo::new);
        let supplier = reader.text(row, &SUPPLIER, SupplierName::new);
        let purchasing_org = reader.text(row, &ORG, PurchasingOrg::new);
        let document_currency = reader.text(row, &CURRENCY, |code| Currency::from_code(&code));
        // A posting in one currency only, such as an FX difference, leaves the
        // other amount blank: it is zero.
        let document_amount = reader.decimal_or_zero(row, &DOCUMENT);
        let local_amount = reader.decimal_or_zero(row, &LOCAL);
        if let (
            Some(month),
            Some(company_code),
            Some(vendor),
            Some(supplier),
            Some(purchasing_org),
            Some(document_currency),
            Some(document_amount),
            Some(local_amount),
        ) = (
            month,
            company_code,
            vendor,
            supplier,
            purchasing_org,
            document_currency,
            document_amount,
            local_amount,
        ) {
            rows.push(PurchaseRow {
                row: Sheet::excel_row(row),
                month,
                company_code,
                vendor,
                vendor_name: reader.optional_text(row, &VENDOR_NAME),
                supplier,
                manufacturer: reader.optional_text(row, &MANUFACTURER),
                purchasing_org,
                document_currency,
                document_amount,
                local_amount,
            });
        }
    }
    reader.finish(rows)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;
    use rust_decimal::Decimal;
    use soda_core::{CompanyCode, Currency, Month, PurchasingOrg, SupplierName, VendorNo};

    use super::*;
    use crate::{
        Cell, CellProblem, ImportError, Sheet, purchases,
        test_support::{n, property, t},
    };

    const HEADERS: [&str; 11] = [
        "Calendar year",
        "Manufacturer (manual)",
        "Supplier (manual)",
        "Purch. Org.",
        "Company code",
        "Vendor",
        "Vendor Name",
        "Posting period",
        "Document foreign currency",
        "Amount in document currency",
        "Amount in local currency EUR",
    ];

    fn data(
        year: f64,
        period: f64,
        vendor: f64,
        currency: &str,
        doc: f64,
        local: f64,
    ) -> Vec<Cell> {
        vec![
            n(year),
            t("Acme Brand"),
            t("Acme"),
            t("ORG1"),
            n(1000.0),
            n(vendor),
            t("Acme Ltd."),
            n(period),
            t(currency),
            n(doc),
            n(local),
        ]
    }

    fn header() -> Vec<Cell> {
        HEADERS.iter().map(|name| t(name)).collect()
    }

    fn sheet(rows: Vec<Vec<Cell>>) -> Sheet {
        Sheet::from_rows("EKV", rows)
    }

    fn expected(
        row: usize,
        month: Month,
        currency: &str,
        doc: &str,
        local: &str,
    ) -> Result<PurchaseRow> {
        Ok(PurchaseRow {
            row,
            month,
            company_code: CompanyCode::new("1000")?,
            vendor: VendorNo::new("200004")?,
            vendor_name: Some("Acme Ltd.".to_owned()),
            supplier: SupplierName::new("Acme")?,
            manufacturer: Some("Acme Brand".to_owned()),
            purchasing_org: PurchasingOrg::new("ORG1")?,
            document_currency: Currency::from_code(currency)?,
            document_amount: doc.parse()?,
            local_amount: local.parse()?,
        })
    }

    #[test]
    fn test_purchases_read_a_flat_export() -> Result<()> {
        let mut unit_row = vec![Cell::Empty; 11];
        unit_row[10] = t("EUR");
        let rows = purchases(&sheet(vec![
            header(),
            unit_row,
            data(2026.0, 1.0, 200_004.0, "EUR", 88_359.25, 88_359.25),
            data(2026.0, 2.0, 200_004.0, "GBP", -1_000.5, -1_150.75),
        ]))?;
        assert_eq!(
            rows,
            vec![
                expected(3, Month::new(2026, 1)?, "EUR", "88359.25", "88359.25")?,
                expected(4, Month::new(2026, 2)?, "GBP", "-1000.5", "-1150.75")?,
            ]
        );
        Ok(())
    }

    #[test]
    fn test_purchases_accept_alias_headers() -> Result<()> {
        let mut aliased = header();
        aliased[3] = t("Purchase Organization");
        aliased[10] = t("Amount in local currency");
        let rows = purchases(&sheet(vec![
            aliased,
            data(2026.0, 3.0, 200_004.0, "EUR", 10.0, 10.0),
        ]))?;
        assert_eq!(rows.len(), 1);
        Ok(())
    }

    #[test]
    fn test_purchases_treat_optional_columns_as_optional() -> Result<()> {
        let rows = purchases(&sheet(vec![
            vec![
                t("Calendar year"),
                t("Supplier (manual)"),
                t("Purch. Org."),
                t("Company code"),
                t("Vendor"),
                t("Posting period"),
                t("Document foreign currency"),
                t("Amount in document currency"),
                t("Amount in local currency EUR"),
            ],
            vec![
                n(2026.0),
                t("Acme"),
                t("ORG1"),
                n(1000.0),
                n(200_004.0),
                n(1.0),
                t("EUR"),
                n(5.0),
                n(5.0),
            ],
        ]))?;
        assert_eq!(rows.first().and_then(|row| row.vendor_name.clone()), None);
        assert_eq!(rows.first().and_then(|row| row.manufacturer.clone()), None);
        Ok(())
    }

    #[test]
    fn test_purchases_report_every_invalid_cell() -> Result<()> {
        let mut missing_vendor = data(2026.0, 1.0, 0.0, "EUR", 1.0, 1.0);
        missing_vendor[5] = Cell::Empty;
        let result = purchases(&sheet(vec![
            header(),
            missing_vendor,
            data(2026.0, 13.0, 200_004.0, "XXX", 1.0, 1.0),
            data(2026.0, 1.5, 200_004.0, "EUR", 1.0, 1.0),
        ]));
        let Err(ImportError::Rows { sheet, problems }) = result else {
            bail!("expected Rows, got {result:?}");
        };
        assert_eq!(sheet, "EKV");
        let found: Vec<(usize, &str)> = problems.iter().map(|p| (p.row, p.column)).collect();
        assert_eq!(
            found,
            vec![
                (2, "Vendor"),
                (3, "Posting period"),
                (3, "Document foreign currency"),
                (4, "Posting period"),
            ]
        );
        assert_eq!(
            problems.first().map(|p| p.problem.clone()),
            Some(CellProblem::Missing)
        );
        Ok(())
    }

    #[test]
    fn test_purchases_skip_total_rows() -> Result<()> {
        let mut total = vec![Cell::Empty; 11];
        total[0] = t("Overall Result");
        total[10] = n(99.0);
        let rows = purchases(&sheet(vec![
            header(),
            data(2026.0, 1.0, 200_004.0, "EUR", 1.0, 1.0),
            total,
        ]))?;
        assert_eq!(rows.len(), 1);
        Ok(())
    }

    #[test]
    fn test_purchases_skip_flat_rows_without_amounts() -> Result<()> {
        let mut no_postings = data(2026.0, 1.0, 200_004.0, "PLN", 0.0, 0.0);
        no_postings[9] = Cell::Empty;
        no_postings[10] = Cell::Empty;
        let rows = purchases(&sheet(vec![
            header(),
            data(2026.0, 1.0, 200_004.0, "EUR", 1.0, 1.0),
            no_postings,
        ]))?;
        assert_eq!(rows.len(), 1);
        Ok(())
    }

    #[test]
    fn test_purchases_read_one_blank_amount_as_zero() -> Result<()> {
        let mut fx_difference = data(2026.0, 4.0, 200_004.0, "GBP", 0.0, 0.91);
        fx_difference[9] = Cell::Empty;
        let mut local_blank = data(2026.0, 5.0, 200_004.0, "GBP", 3.0, 0.0);
        local_blank[10] = Cell::Empty;
        let rows = purchases(&sheet(vec![header(), fx_difference, local_blank]))?;
        let amounts: Vec<(Decimal, Decimal)> = rows
            .iter()
            .map(|row| (row.document_amount, row.local_amount))
            .collect();
        assert_eq!(
            amounts,
            vec![
                (Decimal::ZERO, "0.91".parse()?),
                (Decimal::from(3), Decimal::ZERO),
            ]
        );
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_purchases_ignore_column_order(order in Just((0..11).collect::<Vec<usize>>()).prop_shuffle(),
                                              cents in proptest::collection::vec(-10_000_000_i64..10_000_000, 1..8)) {
            property((|| {
                let mut straight = vec![header()];
                for (index, amount) in cents.iter().enumerate() {
                    let month = f64::from(u8::try_from(index % 12)? + 1);
                    let value = Decimal::new(*amount, 2).to_string().parse::<f64>()?;
                    straight.push(data(2026.0, month, 200_004.0, "EUR", value, value));
                }
                let shuffled: Vec<Vec<Cell>> = straight
                    .iter()
                    .map(|row| order.iter().map(|&i| row[i].clone()).collect())
                    .collect();
                anyhow::ensure!(purchases(&sheet(straight))? == purchases(&sheet(shuffled))?);
                Ok(())
            })())?;
        }
    }
}
