//! Purchases from the BI purchase cube: one row per vendor and month.

use rust_decimal::Decimal;
use soda_core::{CompanyCode, Currency, Month, PurchasingOrg, SupplierName, VendorNo};

use crate::{
    ImportError, Sheet,
    crosstab::{MonthColumn, month_columns},
    header::{Column, find_header},
    reader::Reader,
};

const YEAR: Column = Column::required("Calendar year", &[]);
const PERIOD: Column = Column::required("Posting period", &[]);
const COMPANY: Column = Column::required("Company code", &[]);
const VENDOR: Column = Column::required("Vendor", &[]);
const VENDOR_NAME: Column = Column::optional("Vendor Name", &[]);
const SUPPLIER: Column = Column::required("Supplier (manual)", &[]);
const MANUFACTURER: Column = Column::optional("Manufacturer (manual)", &[]);
const ORG: Column = Column::required("Purch. Org.", &["Purchase Organization"]);
const CURRENCY: Column = Column::required("Document foreign currency", &["Document currency"]);
const DOCUMENT: Column = Column::required("Amount in document currency", &["EKV doc curr"]);
const LOCAL: Column = Column::required(
    "Amount in local currency EUR",
    &["Amount in local currency", "EKV local (€) curr"],
);

const COLUMNS: [Column; 11] = [
    YEAR,
    PERIOD,
    COMPANY,
    VENDOR,
    VENDOR_NAME,
    SUPPLIER,
    MANUFACTURER,
    ORG,
    CURRENCY,
    DOCUMENT,
    LOCAL,
];

/// One month of purchases from one vendor, as the purchase cube reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurchaseRow {
    /// The sheet row, as Excel counts.
    pub row: usize,
    /// The posting month.
    pub month: Month,
    /// The buying company code.
    pub company_code: CompanyCode,
    /// The vendor invoiced.
    pub vendor: VendorNo,
    /// The vendor's name, when exported.
    pub vendor_name: Option<String>,
    /// The supplier's BI name.
    pub supplier: SupplierName,
    /// The manufacturer's BI name, when exported.
    pub manufacturer: Option<String>,
    /// The purchasing organisation.
    pub purchasing_org: PurchasingOrg,
    /// The invoice currency.
    pub document_currency: Currency,
    /// The amount in the invoice currency; negative for credit notes.
    pub document_amount: Decimal,
    /// The amount in local currency (EUR).
    pub local_amount: Decimal,
}

/// A flat purchase export.
fn flat(sheet: &Sheet) -> Result<Vec<PurchaseRow>, ImportError> {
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

/// Reads a purchase export, flat (one row per month) or crosstab (one column
/// per month). When neither layout fits, the flat layout's columns are named.
pub fn purchases(sheet: &Sheet) -> Result<Vec<PurchaseRow>, ImportError> {
    match flat(sheet) {
        Err(flat_error @ ImportError::NoHeaderRow { .. }) => crosstab(sheet)?.ok_or(flat_error),
        other => other,
    }
}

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
fn crosstab(sheet: &Sheet) -> Result<Option<Vec<PurchaseRow>>, ImportError> {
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
    use proptest::prelude::*;
    use rust_decimal::Decimal;
    use soda_core::{CompanyCode, Currency, Month, PurchasingOrg, SupplierName, VendorNo};

    use super::*;
    use crate::{
        Cell, CellProblem, ImportError, Sheet,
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
    fn test_purchases_fail_without_a_header_row() {
        assert!(matches!(
            purchases(&sheet(vec![vec![t("Vendor")]])),
            Err(ImportError::NoHeaderRow { .. })
        ));
    }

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
    fn test_purchases_report_the_flat_columns_when_no_layout_fits() -> Result<()> {
        match purchases(&sheet(vec![vec![t("Something")]])) {
            Err(ImportError::NoHeaderRow { expected, .. }) => {
                assert!(expected.contains(&"Posting period"));
            }
            other => bail!("expected NoHeaderRow, got {other:?}"),
        }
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
