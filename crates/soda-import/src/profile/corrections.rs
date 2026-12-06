//! Purchase corrections: ERP document lines added to the BI purchase volume.

use rust_decimal::Decimal;
use soda_core::{CompanyCode, Currency, Month, VendorNo};

use crate::{ImportError, Sheet, header::Column, reader::Reader};

const YEAR: Column = Column::required("Calendar year", &[]);
const PERIOD: Column = Column::required("Posting period", &[]);
const COMPANY: Column = Column::required("Company code", &[]);
const VENDOR: Column = Column::required("Vendor", &[]);
const CURRENCY: Column = Column::required("Document foreign currency", &["Document currency"]);
const DOCUMENT: Column = Column::required(
    "Amount in document currency (CORR)",
    &["Amount in document currency"],
);
const LOCAL: Column = Column::required(
    "Amount in local currency EUR (CORR)",
    &["Amount in local currency EUR", "Amount in local currency"],
);
const CATEGORY: Column = Column::required("Kategorie", &["Category"]);
const ACCOUNT: Column = Column::optional("Account", &["G/L Account"]);
const DOCUMENT_NUMBER: Column = Column::optional("Document Number", &[]);
const TEXT: Column = Column::optional("Text", &[]);

const COLUMNS: [Column; 11] = [
    YEAR,
    PERIOD,
    COMPANY,
    VENDOR,
    CURRENCY,
    DOCUMENT,
    LOCAL,
    CATEGORY,
    ACCOUNT,
    DOCUMENT_NUMBER,
    TEXT,
];

/// One ERP document line correcting a vendor's purchase volume in a month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectionRow {
    /// The sheet row, as Excel counts.
    pub row: usize,
    /// The posting month.
    pub month: Month,
    /// The company code posted to.
    pub company_code: CompanyCode,
    /// The vendor whose volume is corrected.
    pub vendor: VendorNo,
    /// The document currency.
    pub document_currency: Currency,
    /// The correction in document currency.
    pub document_amount: Decimal,
    /// The correction in local currency (EUR).
    pub local_amount: Decimal,
    /// The correction's category, such as purchase volume or extra cost.
    pub category: String,
    /// The G/L account, when exported.
    pub account: Option<String>,
    /// The ERP document number, when exported.
    pub document_number: Option<String>,
    /// The line text, when exported.
    pub text: Option<String>,
}

/// Reads a corrections sheet: one row per ERP document line.
pub fn corrections(sheet: &Sheet) -> Result<Vec<CorrectionRow>, ImportError> {
    let mut reader = Reader::new(sheet, &COLUMNS)?;
    let data_rows = reader.data_rows(&COLUMNS);
    let mut rows = Vec::with_capacity(data_rows.len());
    for row in data_rows {
        if reader.is_blank(row, &[&DOCUMENT, &LOCAL]) {
            continue;
        }
        let month = reader.month(row, &YEAR, &PERIOD);
        let company_code = reader.text(row, &COMPANY, CompanyCode::new);
        let vendor = reader.text(row, &VENDOR, VendorNo::new);
        let document_currency = reader.text(row, &CURRENCY, |code| Currency::from_code(&code));
        let document_amount = reader.decimal_or_zero(row, &DOCUMENT);
        let local_amount = reader.decimal_or_zero(row, &LOCAL);
        let category = reader.text(row, &CATEGORY, Ok);
        let (
            Some(month),
            Some(company_code),
            Some(vendor),
            Some(document_currency),
            Some(document_amount),
            Some(local_amount),
            Some(category),
        ) = (
            month,
            company_code,
            vendor,
            document_currency,
            document_amount,
            local_amount,
            category,
        )
        else {
            continue;
        };
        rows.push(CorrectionRow {
            row: Sheet::excel_row(row),
            month,
            company_code,
            vendor,
            document_currency,
            document_amount,
            local_amount,
            category,
            account: reader.optional_text(row, &ACCOUNT),
            document_number: reader.optional_text(row, &DOCUMENT_NUMBER),
            text: reader.optional_text(row, &TEXT),
        });
    }
    reader.finish(rows)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use rust_decimal::Decimal;
    use soda_core::{CompanyCode, Currency, Month, VendorNo};

    use super::*;
    use crate::{
        Cell, ImportError, Sheet,
        test_support::{n, t},
    };

    fn header() -> Vec<Cell> {
        [
            "Company code",
            "Account",
            "Document Number",
            "Document foreign currency",
            "Amount in document currency (CORR)",
            "Local Currency",
            "Amount in local currency EUR (CORR)",
            "Text",
            "Vendor",
            "Posting period",
            "Calendar year",
            "Kategorie",
        ]
        .iter()
        .map(|name| t(name))
        .collect()
    }

    fn line(period: f64, document: Cell, local: Cell) -> Vec<Cell> {
        vec![
            n(1000.0),
            n(520_005.0),
            n(5_400_002_397.0),
            t("EUR"),
            document,
            t("EUR"),
            local,
            t("Goods"),
            n(200_051.0),
            n(period),
            n(2026.0),
            t("Einkaufsvolumen"),
        ]
    }

    fn sheet(rows: Vec<Vec<Cell>>) -> Sheet {
        Sheet::from_rows("PV Corrections", rows)
    }

    #[test]
    fn test_corrections_read_document_lines() -> Result<()> {
        let rows = corrections(&sheet(vec![
            header(),
            line(3.0, n(-48_110.65), n(-48_110.65)),
        ]))?;
        assert_eq!(
            rows,
            vec![CorrectionRow {
                row: 2,
                month: Month::new(2026, 3)?,
                company_code: CompanyCode::new("1000")?,
                vendor: VendorNo::new("200051")?,
                document_currency: Currency::from_code("EUR")?,
                document_amount: "-48110.65".parse()?,
                local_amount: "-48110.65".parse()?,
                category: "Einkaufsvolumen".to_owned(),
                account: Some("520005".to_owned()),
                document_number: Some("5400002397".to_owned()),
                text: Some("Goods".to_owned()),
            }]
        );
        Ok(())
    }

    #[test]
    fn test_corrections_accept_plain_amount_headers() -> Result<()> {
        let mut plain = header();
        plain[4] = t("Amount in document currency");
        plain[6] = t("Amount in local currency");
        let rows = corrections(&sheet(vec![plain, line(1.0, n(1.0), n(1.0))]))?;
        assert_eq!(rows.len(), 1);
        Ok(())
    }

    #[test]
    fn test_corrections_skip_empty_lines_and_zero_one_blank_amount() -> Result<()> {
        let rows = corrections(&sheet(vec![
            header(),
            line(1.0, Cell::Empty, Cell::Empty),
            line(2.0, Cell::Empty, n(-0.5)),
        ]))?;
        let amounts: Vec<(Decimal, Decimal)> = rows
            .iter()
            .map(|row| (row.document_amount, row.local_amount))
            .collect();
        assert_eq!(amounts, vec![(Decimal::ZERO, "-0.5".parse()?)]);
        Ok(())
    }

    #[test]
    fn test_corrections_require_a_category() -> Result<()> {
        let mut uncategorised = line(1.0, n(1.0), n(1.0));
        uncategorised[11] = Cell::Empty;
        let result = corrections(&sheet(vec![header(), uncategorised]));
        let Err(ImportError::Rows { problems, .. }) = result else {
            bail!("expected Rows, got {result:?}");
        };
        let found: Vec<(usize, &str)> = problems.iter().map(|p| (p.row, p.column)).collect();
        assert_eq!(found, vec![(2, "Kategorie")]);
        Ok(())
    }
}
