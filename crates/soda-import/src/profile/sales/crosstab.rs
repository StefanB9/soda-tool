//! The crosstab layout: one column per month, measures above them.

use soda_core::{Country, MainSupplierId, Month};

use super::{COUNTRY, MAIN_SUPPLIER, MAIN_SUPPLIER_NAME, NET_SALES, SalesRow, WEIGHT};
use crate::{
    ImportError, Sheet,
    crosstab::{MonthColumn, month_columns},
    header::{Column, filter_value, find_header},
    reader::Reader,
};

const COUNTRY_IF_ANY: Column =
    Column::optional("SO Target Country ISO Code", &["Target country", "Country"]);
const KEYS: [Column; 3] = [MAIN_SUPPLIER, MAIN_SUPPLIER_NAME, COUNTRY_IF_ANY];

/// The columns of one month: net sales, and weight when exported.
struct MonthSlots {
    month: Month,
    net_sales: Option<usize>,
    weight: Option<usize>,
}

/// A crosstab sales export, or `None` when the sheet is not one. Without a
/// country column, a single-country "SO Target Country ISO Code" filter gives
/// every row's country. Blank keys repeat the row above, as BI suppresses them.
pub(super) fn read(sheet: &Sheet) -> Result<Option<Vec<SalesRow>>, ImportError> {
    let header = match find_header(sheet, &KEYS) {
        Err(ImportError::NoHeaderRow { .. }) => return Ok(None),
        other => other?,
    };
    // A header row with a net sales column is a flat export, however
    // incomplete; its own errors are the helpful ones.
    if find_header(sheet, &[MAIN_SUPPLIER, NET_SALES]).is_ok_and(|flat| flat.row() == header.row())
    {
        return Ok(None);
    }
    let filtered_country = if header.position(&COUNTRY_IF_ANY).is_some() {
        None
    } else {
        Some(
            single_country(sheet).ok_or_else(|| ImportError::NoHeaderRow {
                sheet: sheet.name().to_owned(),
                expected: vec![MAIN_SUPPLIER.name(), COUNTRY.name()],
            })?,
        )
    };
    let slots = month_slots(sheet, month_columns(sheet, &header, &KEYS)?)?;
    let repeated: Vec<usize> = KEYS.iter().filter_map(|key| header.position(key)).collect();
    let filled = sheet.filled_down(&header.data_rows(sheet, &KEYS), &repeated);
    let mut reader = Reader::new(&filled, &KEYS)?;
    let data_rows = reader.data_rows(&KEYS);
    let mut rows = Vec::with_capacity(data_rows.len() * slots.len());
    for row in data_rows {
        let main_supplier = reader.text(row, &MAIN_SUPPLIER, MainSupplierId::new);
        let country = match filtered_country {
            Some(country) => Some(country),
            None => reader.text(row, &COUNTRY_IF_ANY, |code| Country::from_code(&code)),
        };
        let (Some(main_supplier), Some(country)) = (main_supplier, country) else {
            continue;
        };
        for slot in &slots {
            let net_sales = slot
                .net_sales
                .and_then(|column| reader.decimal_at(row, column, NET_SALES.name()));
            let weight_kg = slot
                .weight
                .and_then(|column| reader.decimal_at(row, column, WEIGHT.name()));
            let Some(net_sales) = net_sales else {
                continue;
            };
            rows.push(SalesRow {
                row: Sheet::excel_row(row),
                month: slot.month,
                main_supplier: main_supplier.clone(),
                main_supplier_name: reader.optional_text(row, &MAIN_SUPPLIER_NAME),
                country,
                net_sales,
                weight_kg,
            });
        }
    }
    reader.finish(rows).map(Some)
}

/// The country of a filter naming exactly one.
fn single_country(sheet: &Sheet) -> Option<Country> {
    let code = filter_value(sheet, &[COUNTRY.name()])?.text()?;
    Country::from_code(&code).ok()
}

/// Groups month columns by month and measure: net sales (also unlabelled) or
/// weight; any other measure cannot be imported as sales.
fn month_slots(sheet: &Sheet, columns: Vec<MonthColumn>) -> Result<Vec<MonthSlots>, ImportError> {
    let mut slots: Vec<MonthSlots> = Vec::with_capacity(12);
    for column in columns {
        let measure = column.measure.as_deref().map(str::to_lowercase);
        let is_weight = match measure.as_deref() {
            None => false,
            Some(label) if label.contains("net sales") => false,
            Some(label) if label.contains("weight") || label.contains("kg") => true,
            Some(_) => {
                return Err(ImportError::UnknownMeasure {
                    sheet: sheet.name().to_owned(),
                    measure: column.measure.unwrap_or_default(),
                });
            }
        };
        let index = if let Some(found) = slots.iter().position(|slot| slot.month == column.month) {
            found
        } else {
            slots.push(MonthSlots {
                month: column.month,
                net_sales: None,
                weight: None,
            });
            slots.len() - 1
        };
        if let Some(slot) = slots.get_mut(index) {
            if is_weight {
                slot.weight = Some(column.column);
            } else {
                slot.net_sales = Some(column.column);
            }
        }
    }
    if slots.iter().any(|slot| slot.net_sales.is_none()) {
        return Err(ImportError::NoMonthColumns {
            sheet: sheet.name().to_owned(),
        });
    }
    Ok(slots)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use rust_decimal::Decimal;
    use soda_core::Month;

    use crate::{
        Cell, ImportError, Sheet, sales,
        test_support::{n, t},
    };

    fn cube(filters: Vec<Vec<Cell>>, measure: &str, keys: &[&str], data: Vec<Vec<Cell>>) -> Sheet {
        let width = keys.len();
        let mut months = vec![t(""); width];
        months.extend([t("01.2026"), t("02.2026")]);
        let mut measures = vec![t(""); width];
        measures.extend([t(measure), t(measure)]);
        let mut header: Vec<Cell> = keys.iter().map(|key| t(key)).collect();
        header.extend([t("EUR"), t("EUR")]);
        let mut rows = Vec::with_capacity(filters.len() + 3 + data.len());
        let pad = |mut row: Vec<Cell>, filter: Option<Vec<Cell>>| {
            if let Some(filter) = filter {
                let mut with_filter = filter;
                with_filter.push(t(""));
                with_filter.append(&mut row);
                with_filter
            } else {
                let mut empty = vec![t(""), t(""), t("")];
                empty.append(&mut row);
                empty
            }
        };
        let mut filters = filters.into_iter();
        rows.push(pad(months, filters.next()));
        rows.push(pad(measures, filters.next()));
        rows.push(pad(header, filters.next()));
        for row in data {
            rows.push(pad(row, filters.next()));
        }
        Sheet::from_rows("Sales Cube", rows)
    }

    #[test]
    fn test_sales_read_a_crosstab_with_a_country_column() -> Result<()> {
        let sheet = cube(
            vec![vec![t("Filter"), t("")]],
            "Net Sales",
            &["PhyA Main Supplier", "SO Target Country ISO Code"],
            vec![
                vec![n(30.0), t("DE"), n(100.0), n(200.5)],
                vec![t(""), t("AT"), Cell::Empty, n(7.0)],
            ],
        );
        let rows = sales(&sheet)?;
        let summary: Vec<(usize, Month, &str, &str, Decimal)> = rows
            .iter()
            .map(|row| {
                (
                    row.row,
                    row.month,
                    row.main_supplier.as_str(),
                    row.country.code(),
                    row.net_sales,
                )
            })
            .collect();
        let (jan, feb) = (Month::new(2026, 1)?, Month::new(2026, 2)?);
        assert_eq!(
            summary,
            vec![
                (4, jan, "30", "DE", Decimal::from(100)),
                (4, feb, "30", "DE", "200.5".parse()?),
                (5, feb, "30", "AT", Decimal::from(7)),
            ]
        );
        Ok(())
    }

    #[test]
    fn test_sales_crosstab_takes_a_single_country_from_the_filter() -> Result<()> {
        let sheet = cube(
            vec![
                vec![t("Filter"), t("")],
                vec![t("SO Target Country ISO Code"), t("SE")],
            ],
            "Net Sales",
            &["PhyA Main Supplier"],
            vec![vec![n(30.0), n(1.0), n(2.0)]],
        );
        let rows = sales(&sheet)?;
        assert!(rows.iter().all(|row| row.country.code() == "SE"));
        assert_eq!(rows.len(), 2);
        Ok(())
    }

    #[test]
    fn test_sales_crosstab_needs_a_country_column_or_a_single_country_filter() -> Result<()> {
        let sheet = cube(
            vec![
                vec![t("Filter"), t("")],
                vec![t("SO Target Country ISO Code"), t("SE; NO")],
            ],
            "Net Sales",
            &["PhyA Main Supplier"],
            vec![vec![n(30.0), n(1.0), n(2.0)]],
        );
        match sales(&sheet) {
            Err(ImportError::NoHeaderRow { expected, .. }) => {
                assert!(expected.contains(&"SO Target Country ISO Code"));
            }
            other => bail!("expected NoHeaderRow, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_sales_crosstab_rejects_measures_other_than_net_sales() -> Result<()> {
        let sheet = cube(
            vec![vec![t("Filter"), t("")]],
            "PrcPosQty",
            &["PhyA Main Supplier", "SO Target Country ISO Code"],
            vec![vec![n(30.0), t("DE"), n(1.0), n(2.0)]],
        );
        match sales(&sheet) {
            Err(ImportError::UnknownMeasure { sheet, measure }) => {
                assert_eq!(sheet, "Sales Cube");
                assert_eq!(measure, "PrcPosQty");
            }
            other => bail!("expected UnknownMeasure, got {other:?}"),
        }
        Ok(())
    }
}
