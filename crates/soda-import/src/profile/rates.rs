//! Monthly exchange rates (BMF): one row per month, one column per currency.

use rust_decimal::Decimal;
use soda_core::{Currency, Month};

use crate::{CellProblem, ImportError, Sheet, header::Column, reader::Reader};

const MONTH: Column = Column::required("Month", &["Monat"]);
const STATUS: Column = Column::required("p/f", &["Status"]);
const COLUMNS: [Column; 2] = [MONTH, STATUS];
const RATE: Column = Column::required("Rate", &[]);
const CURRENCY_COLUMNS: &str = "a currency code";

/// Whether a published rate may still change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateStatus {
    /// Published ahead of the final figure.
    Provisional,
    /// Final; a later import does not change it.
    Final,
}

impl RateStatus {
    /// Reads `final` / `f` or `provisional` / `p` / `preliminary` /
    /// `vorläufig`, in any case.
    pub fn from_word(word: &str) -> Option<Self> {
        match word.trim().to_lowercase().as_str() {
            "final" | "f" => Some(Self::Final),
            "provisional" | "p" | "preliminary" | "vorläufig" => Some(Self::Provisional),
            _ => None,
        }
    }
}

/// One month's rate of one currency: units of it per euro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateRow {
    /// The sheet row, as Excel counts.
    pub row: usize,
    /// The month the rate applies to.
    pub month: Month,
    /// The foreign currency.
    pub currency: Currency,
    /// Units of the currency per euro; always positive.
    pub rate: Decimal,
    /// Provisional or final.
    pub status: RateStatus,
}

/// Reads a rates sheet: a month column, a status column, and one column per
/// currency named by its code. A month without rates yet is skipped.
pub fn rates(sheet: &Sheet) -> Result<Vec<RateRow>, ImportError> {
    let mut reader = Reader::new(sheet, &COLUMNS)?;
    let header_row = reader.header().row();
    let currencies: Vec<(usize, Currency)> = sheet
        .row(header_row)
        .iter()
        .enumerate()
        .filter_map(|(column, cell)| {
            let currency = Currency::from_code(&cell.text()?).ok()?;
            (currency.code() != "EUR").then_some((column, currency))
        })
        .collect();
    if currencies.is_empty() {
        return Err(ImportError::NoHeaderRow {
            sheet: sheet.name().to_owned(),
            expected: vec![MONTH.name(), CURRENCY_COLUMNS, STATUS.name()],
        });
    }
    let data_rows = reader.data_rows(&COLUMNS);
    let mut rows = Vec::with_capacity(data_rows.len() * currencies.len());
    for row in data_rows {
        let quoted: Vec<(Currency, Decimal)> = currencies
            .iter()
            .filter_map(|&(column, currency)| {
                reader
                    .decimal_at(row, column, RATE.name())
                    .map(|rate| (currency, rate))
            })
            .collect();
        if quoted.is_empty() {
            continue;
        }
        let month = reader.month_cell(row, &MONTH);
        let status = reader.required(row, &STATUS, |cell| {
            cell.text()
                .map(|word| {
                    RateStatus::from_word(&word).ok_or_else(|| {
                        CellProblem::Invalid(format!("not final or provisional: {word:?}"))
                    })
                })
                .transpose()
        });
        let mut valid = Vec::with_capacity(quoted.len());
        for (currency, rate) in quoted {
            if rate > Decimal::ZERO {
                valid.push((currency, rate));
            } else {
                reader.problem::<()>(
                    row,
                    &RATE,
                    CellProblem::Invalid(format!("{currency} rate must be positive: {rate}")),
                );
            }
        }
        let (Some(month), Some(status)) = (month, status) else {
            continue;
        };
        rows.extend(valid.into_iter().map(|(currency, rate)| RateRow {
            row: Sheet::excel_row(row),
            month,
            currency,
            rate,
            status,
        }));
    }
    reader.finish(rows)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use rust_decimal::Decimal;
    use soda_core::Month;

    use super::*;
    use crate::{
        Cell, ImportError, Sheet,
        test_support::{n, t},
    };

    fn sheet(data: Vec<Vec<Cell>>) -> Sheet {
        let mut rows = vec![
            vec![t(""), t(""), t("Foreign currency x-rates (BMF)")],
            vec![],
            vec![
                t("Ref ID"),
                t("Month"),
                t("GBP"),
                t("PLN"),
                t("USD"),
                t("p/f"),
            ],
        ];
        rows.extend(data);
        Sheet::from_rows("x-rates NEW", rows)
    }

    #[test]
    fn test_rates_read_one_rate_per_currency_and_month() -> Result<()> {
        let rows = rates(&sheet(vec![
            vec![
                n(1.0),
                n(46_023.0),
                n(0.86828),
                n(4.2127),
                n(1.1738),
                t("final"),
            ],
            vec![
                n(2.0),
                n(46_054.0),
                n(0.87032),
                Cell::Empty,
                n(1.1824),
                t("p"),
            ],
        ]))?;
        let summary: Vec<(usize, Month, &str, Decimal, RateStatus)> = rows
            .iter()
            .map(|row| {
                (
                    row.row,
                    row.month,
                    row.currency.code(),
                    row.rate,
                    row.status,
                )
            })
            .collect();
        let (jan, feb) = (Month::new(2026, 1)?, Month::new(2026, 2)?);
        assert_eq!(
            summary,
            vec![
                (4, jan, "GBP", "0.86828".parse()?, RateStatus::Final),
                (4, jan, "PLN", "4.2127".parse()?, RateStatus::Final),
                (4, jan, "USD", "1.1738".parse()?, RateStatus::Final),
                (5, feb, "GBP", "0.87032".parse()?, RateStatus::Provisional),
                (5, feb, "USD", "1.1824".parse()?, RateStatus::Provisional),
            ]
        );
        Ok(())
    }

    #[test]
    fn test_rates_skip_months_without_rates() -> Result<()> {
        let rows = rates(&sheet(vec![vec![n(12.0), n(46_357.0)]]))?;
        assert_eq!(rows, Vec::new());
        Ok(())
    }

    #[test]
    fn test_rate_status_words() {
        for (word, status) in [
            ("final", Some(RateStatus::Final)),
            ("F", Some(RateStatus::Final)),
            ("provisional", Some(RateStatus::Provisional)),
            ("p", Some(RateStatus::Provisional)),
            ("preliminary", Some(RateStatus::Provisional)),
            ("vorläufig", Some(RateStatus::Provisional)),
            ("maybe", None),
        ] {
            assert_eq!(RateStatus::from_word(word), status, "{word}");
        }
    }

    #[test]
    fn test_rates_report_missing_status_and_bad_rates() -> Result<()> {
        let result = rates(&sheet(vec![
            vec![
                n(1.0),
                n(46_023.0),
                n(0.86828),
                Cell::Empty,
                Cell::Empty,
                Cell::Empty,
            ],
            vec![
                n(2.0),
                n(46_054.0),
                n(0.0),
                n(-1.0),
                Cell::Empty,
                t("final"),
            ],
        ]));
        let Err(ImportError::Rows { problems, .. }) = result else {
            bail!("expected Rows, got {result:?}");
        };
        let found: Vec<(usize, &str)> = problems.iter().map(|p| (p.row, p.column)).collect();
        assert_eq!(found, vec![(4, "p/f"), (5, "Rate"), (5, "Rate")]);
        Ok(())
    }

    #[test]
    fn test_rates_need_currency_columns() -> Result<()> {
        let rows = vec![vec![t("Month"), t("p/f")], vec![n(46_023.0), t("final")]];
        match rates(&Sheet::from_rows("x-rates", rows)) {
            Err(ImportError::NoHeaderRow { expected, .. }) => {
                assert_eq!(expected, vec!["Month", "a currency code", "p/f"]);
            }
            other => bail!("expected NoHeaderRow, got {other:?}"),
        }
        Ok(())
    }
}
