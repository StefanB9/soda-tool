//! The crosstab layout: one column per month, keys shown once per group.

use rust_decimal::Decimal;
use soda_core::{CompanyCode, Currency, Month, PurchasingOrg, SupplierName, VendorNo};

use super::{COMPANY, DOCUMENT, LOCAL, MANUFACTURER, ORG, PurchaseRow, SUPPLIER, VENDOR};
use crate::{
    ImportError, Sheet,
    crosstab::{MonthColumn, month_columns},
    header::{Column, find_header},
    reader::Reader,
};

const CURRENCY_IF_ANY: Column =
    Column::optional("Document foreign currency", &["Document currency"]);

const CROSSTAB_KEYS: [Column; 6] = [
    SUPPLIER,
    MANUFACTURER,
    ORG,
    COMPANY,
    VENDOR,
    CURRENCY_IF_ANY,
];

/// The month columns of one month: local amounts, and document amounts when
/// the crosstab has them.
struct MonthPair {
    month: Month,
    local: Option<usize>,
    document: Option<usize>,
}

/// Groups month columns by month, by their measure: document or local amounts.
fn month_pairs(columns: Vec<MonthColumn>) -> Vec<MonthPair> {
    let mut pairs: Vec<MonthPair> = Vec::with_capacity(12);
    for column in columns {
        let is_document = column
            .measure
            .as_deref()
            .is_some_and(|measure| measure.to_lowercase().contains("document"));
        let index = if let Some(found) = pairs.iter().position(|pair| pair.month == column.month) {
            found
        } else {
            pairs.push(MonthPair {
                month: column.month,
                local: None,
                document: None,
            });
            pairs.len() - 1
        };
        if let Some(pair) = pairs.get_mut(index) {
            if is_document {
                pair.document = Some(column.column);
            } else {
                pair.local = Some(column.column);
            }
        }
    }
    pairs
}

/// Document amounts need their currency: the crosstab's key columns plus it.
fn missing_currency(sheet: &Sheet) -> ImportError {
    let mut expected: Vec<&'static str> = CROSSTAB_KEYS
        .iter()
        .filter(|key| key.is_required())
        .map(Column::name)
        .collect();
    expected.push(CURRENCY_IF_ANY.name());
    ImportError::NoHeaderRow {
        sheet: sheet.name().to_owned(),
        expected,
    }
}

/// A crosstab purchase export, or `None` when the sheet is not one. BI shows a
/// key only on the first row of its group, so blank keys repeat the row above.
/// Without document-currency columns the document amount is the local (EUR)
/// amount.
pub(super) fn read(sheet: &Sheet) -> Result<Option<Vec<PurchaseRow>>, ImportError> {
    let header = match find_header(sheet, &CROSSTAB_KEYS) {
        Err(ImportError::NoHeaderRow { .. }) => return Ok(None),
        other => other?,
    };
    let repeated: Vec<usize> = [SUPPLIER, MANUFACTURER, ORG, COMPANY, CURRENCY_IF_ANY]
        .iter()
        .filter_map(|key| header.position(key))
        .collect();
    let filled = sheet.filled_down(&header.data_rows(sheet, &CROSSTAB_KEYS), &repeated);
    let mut reader = Reader::new(&filled, &CROSSTAB_KEYS)?;
    let pairs = month_pairs(month_columns(sheet, reader.header(), &CROSSTAB_KEYS)?);
    let has_document = pairs.iter().any(|pair| pair.document.is_some());
    if has_document && reader.header().position(&CURRENCY_IF_ANY).is_none() {
        return Err(missing_currency(sheet));
    }
    if pairs.iter().any(|pair| pair.local.is_none()) {
        return Err(ImportError::NoMonthColumns {
            sheet: sheet.name().to_owned(),
        });
    }
    let euro =
        Currency::from_code("EUR").map_err(|error| ImportError::Workbook(error.to_string()))?;
    let data_rows = reader.data_rows(&CROSSTAB_KEYS);
    let mut rows = Vec::with_capacity(data_rows.len() * pairs.len());
    for row in data_rows {
        let company_code = reader.text(row, &COMPANY, CompanyCode::new);
        let vendor = reader.text(row, &VENDOR, VendorNo::new);
        let supplier = reader.text(row, &SUPPLIER, SupplierName::new);
        let purchasing_org = reader.text(row, &ORG, PurchasingOrg::new);
        let currency = if has_document {
            reader.text(row, &CURRENCY_IF_ANY, |code| Currency::from_code(&code))
        } else {
            Some(euro)
        };
        let (
            Some(company_code),
            Some(vendor),
            Some(supplier),
            Some(purchasing_org),
            Some(currency),
        ) = (company_code, vendor, supplier, purchasing_org, currency)
        else {
            continue;
        };
        for pair in &pairs {
            let local = pair
                .local
                .and_then(|column| reader.decimal_at(row, column, LOCAL.name()));
            let document = pair
                .document
                .and_then(|column| reader.decimal_at(row, column, DOCUMENT.name()));
            // As in the flat layout, one blank amount beside a given one is
            // zero.
            let (local_amount, document_amount) = match (local, document, pair.document) {
                (None, None, _) => continue,
                (Some(local), None, None) => (local, local),
                (Some(local), None, Some(_)) => (local, Decimal::ZERO),
                (None, Some(document), _) => (Decimal::ZERO, document),
                (Some(local), Some(document), _) => (local, document),
            };
            rows.push(PurchaseRow {
                row: Sheet::excel_row(row),
                month: pair.month,
                company_code: company_code.clone(),
                vendor: vendor.clone(),
                vendor_name: None,
                supplier: supplier.clone(),
                manufacturer: reader.optional_text(row, &MANUFACTURER),
                purchasing_org: purchasing_org.clone(),
                document_currency: currency,
                document_amount,
                local_amount,
            });
        }
    }
    reader.finish(rows).map(Some)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use rust_decimal::Decimal;
    use soda_core::Month;

    use crate::{
        Cell, ImportError, Sheet, purchases,
        test_support::{n, t},
    };

    fn cube(month_row: Vec<Cell>, measure_row: Vec<Cell>, data_rows: Vec<Vec<Cell>>) -> Sheet {
        let mut header = vec![
            t("Company code"),
            t("1000"),
            t(""),
            t("Supplier (manual)"),
            t("Purch. Org."),
            t("Company code"),
            t("Vendor"),
            t(""),
        ];
        header.extend(month_row.iter().map(|_| t("EUR")));
        let mut first = vec![
            t("Filter"),
            t(""),
            t(""),
            t(""),
            t(""),
            t(""),
            t(""),
            t("Posting period"),
        ];
        first.extend(month_row);
        let mut second = vec![
            t("Calendar Year"),
            n(2026.0),
            t(""),
            t(""),
            t(""),
            t(""),
            t(""),
            t(""),
        ];
        second.extend(measure_row);
        let mut rows = vec![first, second, header];
        rows.extend(data_rows);
        Sheet::from_rows("Purchase Cube", rows)
    }

    fn keys(vendor: f64, name: &str) -> Vec<Cell> {
        vec![
            t(""),
            t(""),
            t(""),
            t("Acme"),
            t("ORG1"),
            n(1000.0),
            n(vendor),
            t(name),
        ]
    }

    fn with(mut keys: Vec<Cell>, values: &[Cell]) -> Vec<Cell> {
        keys.extend_from_slice(values);
        keys
    }

    #[test]
    fn test_purchases_read_a_crosstab_with_local_amounts() -> Result<()> {
        let local = t("Amount in local currency");
        let rows = purchases(&cube(
            vec![n(1.0), n(2.0)],
            vec![local.clone(), local],
            vec![
                with(keys(200_004.0, "#Acme"), &[n(200_568.4), Cell::Empty]),
                with(keys(200_022.0, "#Acme UK"), &[n(-5.0), n(7.25)]),
            ],
        ))?;
        let summary: Vec<(usize, Month, &str, Decimal, Decimal, &str)> = rows
            .iter()
            .map(|row| {
                (
                    row.row,
                    row.month,
                    row.vendor.as_str(),
                    row.document_amount,
                    row.local_amount,
                    row.document_currency.code(),
                )
            })
            .collect();
        let (jan, feb) = (Month::new(2026, 1)?, Month::new(2026, 2)?);
        assert_eq!(
            summary,
            vec![
                (
                    4,
                    jan,
                    "200004",
                    "200568.4".parse()?,
                    "200568.4".parse()?,
                    "EUR"
                ),
                (
                    5,
                    jan,
                    "200022",
                    Decimal::from(-5),
                    Decimal::from(-5),
                    "EUR"
                ),
                (5, feb, "200022", "7.25".parse()?, "7.25".parse()?, "EUR"),
            ]
        );
        assert!(rows.iter().all(|row| row.vendor_name.is_none()));
        Ok(())
    }

    #[test]
    fn test_purchases_crosstab_pairs_document_and_local_amounts() -> Result<()> {
        let mut sheet_rows = vec![
            vec![
                t("Filter"),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t("Posting period"),
                n(3.0),
                n(3.0),
            ],
            vec![
                t("Calendar Year"),
                n(2026.0),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t("Amount in document currency"),
                t("Amount in local currency"),
            ],
            vec![
                t(""),
                t(""),
                t(""),
                t("Supplier (manual)"),
                t("Purch. Org."),
                t("Company code"),
                t("Vendor"),
                t("Document foreign currency"),
                t(""),
                t(""),
                t("EUR"),
            ],
        ];
        sheet_rows.push(vec![
            t(""),
            t(""),
            t(""),
            t("Acme"),
            t("ORG1"),
            n(1000.0),
            n(200_004.0),
            t("GBP"),
            t(""),
            n(100.0),
            n(115.5),
        ]);
        let rows = purchases(&Sheet::from_rows("Cube", sheet_rows))?;
        let summary: Vec<(&str, Decimal, Decimal)> = rows
            .iter()
            .map(|row| {
                (
                    row.document_currency.code(),
                    row.document_amount,
                    row.local_amount,
                )
            })
            .collect();
        assert_eq!(summary, vec![("GBP", Decimal::from(100), "115.5".parse()?)]);
        Ok(())
    }

    #[test]
    fn test_purchases_crosstab_needs_the_currency_with_document_amounts() -> Result<()> {
        let rows = vec![
            vec![
                t("Filter"),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t("Posting period"),
                n(3.0),
            ],
            vec![
                t("Calendar Year"),
                n(2026.0),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t(""),
                t("Amount in document currency"),
            ],
            vec![
                t(""),
                t(""),
                t(""),
                t("Supplier (manual)"),
                t("Purch. Org."),
                t("Company code"),
                t("Vendor"),
                t(""),
                t(""),
            ],
            vec![
                t(""),
                t(""),
                t(""),
                t("Acme"),
                t("ORG1"),
                n(1000.0),
                n(200_004.0),
                t(""),
                n(100.0),
            ],
        ];
        match purchases(&Sheet::from_rows("Cube", rows)) {
            Err(ImportError::NoHeaderRow { expected, .. }) => {
                assert!(expected.contains(&"Document foreign currency"));
                assert!(!expected.contains(&"Posting period"));
            }
            other => bail!("expected NoHeaderRow, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_purchases_crosstab_repeats_suppressed_keys() -> Result<()> {
        let local = t("Amount in local currency");
        let second_vendor = vec![
            t(""),
            t(""),
            t(""),
            t(""),
            t(""),
            t(""),
            n(200_022.0),
            t("#Acme UK"),
        ];
        let rows = purchases(&cube(
            vec![n(1.0)],
            vec![local],
            vec![
                with(keys(200_004.0, "#Acme"), &[n(10.0)]),
                with(second_vendor, &[n(20.0)]),
            ],
        ))?;
        let summary: Vec<(&str, &str, &str, &str)> = rows
            .iter()
            .map(|row| {
                (
                    row.vendor.as_str(),
                    row.supplier.as_str(),
                    row.purchasing_org.as_str(),
                    row.company_code.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("200004", "Acme", "ORG1", "1000"),
                ("200022", "Acme", "ORG1", "1000"),
            ]
        );
        Ok(())
    }
}
