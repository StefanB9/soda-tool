//! The flat layout: one row per main supplier, country and month.

use soda_core::{Country, MainSupplierId};

use super::{
    COUNTRY, MAIN_SUPPLIER, MAIN_SUPPLIER_NAME, MONTH, MONTH_NUMBER, NET_SALES, SalesRow, WEIGHT,
    YEAR,
};
use crate::{ImportError, Sheet, header::Column, reader::Reader};

const WITH_MONTH: [Column; 6] = [
    MONTH,
    MAIN_SUPPLIER,
    MAIN_SUPPLIER_NAME,
    COUNTRY,
    NET_SALES,
    WEIGHT,
];
const WITH_YEAR_AND_MONTH: [Column; 7] = [
    YEAR,
    MONTH_NUMBER,
    MAIN_SUPPLIER,
    MAIN_SUPPLIER_NAME,
    COUNTRY,
    NET_SALES,
    WEIGHT,
];

/// A flat sales export; the month is one column (`MM.YYYY`, `YYYY-MM` or a
/// date) or a year and a month column.
pub(super) fn read(sheet: &Sheet) -> Result<Vec<SalesRow>, ImportError> {
    let (mut reader, columns, by_parts) = match Reader::new(sheet, &WITH_MONTH) {
        Ok(reader) => (reader, &WITH_MONTH[..], false),
        Err(first @ ImportError::NoHeaderRow { .. }) => {
            match Reader::new(sheet, &WITH_YEAR_AND_MONTH) {
                Ok(reader) => (reader, &WITH_YEAR_AND_MONTH[..], true),
                Err(ImportError::NoHeaderRow { .. }) => return Err(first),
                Err(other) => return Err(other),
            }
        }
        Err(other) => return Err(other),
    };
    let data_rows = reader.data_rows(columns);
    let mut rows = Vec::with_capacity(data_rows.len());
    for row in data_rows {
        let month = if by_parts {
            reader.month(row, &YEAR, &MONTH_NUMBER)
        } else {
            reader.month_cell(row, &MONTH)
        };
        let main_supplier = reader.text(row, &MAIN_SUPPLIER, MainSupplierId::new);
        let country = reader.text(row, &COUNTRY, |code| Country::from_code(&code));
        let net_sales = reader.decimal(row, &NET_SALES);
        let weight_kg = reader.optional_decimal(row, &WEIGHT);
        let (Some(month), Some(main_supplier), Some(country), Some(net_sales)) =
            (month, main_supplier, country, net_sales)
        else {
            continue;
        };
        rows.push(SalesRow {
            row: Sheet::excel_row(row),
            month,
            main_supplier,
            main_supplier_name: reader.optional_text(row, &MAIN_SUPPLIER_NAME),
            country,
            net_sales,
            weight_kg,
        });
    }
    reader.finish(rows)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;
    use rust_decimal::Decimal;
    use soda_core::{Country, MainSupplierId, Month};

    use crate::{
        Cell, ImportError, SalesRow, Sheet, sales,
        test_support::{n, property, t},
    };

    fn header() -> Vec<Cell> {
        [
            "SO Date - Year Month",
            "PhyA Main Supplier",
            "Main supplier name",
            "SO Target Country ISO Code",
            "Net Sales",
            "Weight (kg)",
        ]
        .iter()
        .map(|name| t(name))
        .collect()
    }

    fn line(month: &str, supplier: f64, country: &str, net: f64, kg: Cell) -> Vec<Cell> {
        vec![
            t(month),
            n(supplier),
            t("Acme Food"),
            t(country),
            n(net),
            kg,
        ]
    }

    fn sheet(rows: Vec<Vec<Cell>>) -> Sheet {
        Sheet::from_rows("Sales", rows)
    }

    #[test]
    fn test_sales_read_a_flat_export() -> Result<()> {
        let rows = sales(&sheet(vec![
            header(),
            line("01.2026", 30.0, "DE", 1_234.5, n(250.0)),
            line("2026-02", 30.0, "SE", -10.0, Cell::Empty),
        ]))?;
        assert_eq!(
            rows,
            vec![
                SalesRow {
                    row: 2,
                    month: Month::new(2026, 1)?,
                    main_supplier: MainSupplierId::new("30")?,
                    main_supplier_name: Some("Acme Food".to_owned()),
                    country: Country::from_code("DE")?,
                    net_sales: "1234.5".parse()?,
                    weight_kg: Some(Decimal::from(250)),
                },
                SalesRow {
                    row: 3,
                    month: Month::new(2026, 2)?,
                    main_supplier: MainSupplierId::new("30")?,
                    main_supplier_name: Some("Acme Food".to_owned()),
                    country: Country::from_code("SE")?,
                    net_sales: Decimal::from(-10),
                    weight_kg: None,
                },
            ]
        );
        Ok(())
    }

    #[test]
    fn test_sales_take_the_month_from_year_and_month_columns() -> Result<()> {
        let rows = sales(&sheet(vec![
            vec![
                t("order_yr"),
                t("order_mth"),
                t("main_supplier_id"),
                t("Country"),
                t("net_sales"),
            ],
            vec![n(2025.0), n(6.0), n(7.0), t("AT"), n(5.5)],
        ]))?;
        assert_eq!(
            rows.first().map(|row| row.month),
            Some(Month::new(2025, 6)?)
        );
        Ok(())
    }

    #[test]
    fn test_sales_read_a_date_as_its_month() -> Result<()> {
        let rows = sales(&sheet(vec![
            header(),
            vec![n(46_023.0), n(30.0), t(""), t("DE"), n(1.0)],
        ]))?;
        assert_eq!(
            rows.first().map(|row| row.month),
            Some(Month::new(2026, 1)?)
        );
        Ok(())
    }

    #[test]
    fn test_sales_require_a_country_and_a_month() -> Result<()> {
        let result = sales(&sheet(vec![
            header(),
            line("01.2026", 30.0, "", 1.0, Cell::Empty),
            line("13.2026", 30.0, "de", 1.0, Cell::Empty),
        ]));
        let Err(ImportError::Rows { problems, .. }) = result else {
            bail!("expected Rows, got {result:?}");
        };
        let found: Vec<(usize, &str)> = problems.iter().map(|p| (p.row, p.column)).collect();
        assert_eq!(
            found,
            vec![
                (2, "SO Target Country ISO Code"),
                (3, "SO Date - Year Month"),
                (3, "SO Target Country ISO Code"),
            ]
        );
        Ok(())
    }

    #[test]
    fn test_sales_need_a_month_column_or_year_and_month() -> Result<()> {
        match sales(&sheet(vec![vec![
            t("PhyA Main Supplier"),
            t("SO Target Country ISO Code"),
            t("Net Sales"),
        ]])) {
            Err(ImportError::NoHeaderRow { expected, .. }) => {
                assert!(expected.contains(&"SO Date - Year Month"));
            }
            other => bail!("expected NoHeaderRow, got {other:?}"),
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_sales_ignore_column_order(order in Just((0..6).collect::<Vec<usize>>()).prop_shuffle(),
                                          cents in proptest::collection::vec(-10_000_000_i64..10_000_000, 1..8)) {
            property((|| {
                let mut straight = vec![header()];
                for (index, amount) in cents.iter().enumerate() {
                    let month = format!("{:02}.2026", index % 12 + 1);
                    let value = Decimal::new(*amount, 2).to_string().parse::<f64>()?;
                    straight.push(line(&month, 30.0, "DE", value, n(1.5)));
                }
                let shuffled: Vec<Vec<Cell>> = straight
                    .iter()
                    .map(|row| order.iter().map(|&i| row[i].clone()).collect())
                    .collect();
                anyhow::ensure!(sales(&sheet(straight))? == sales(&sheet(shuffled))?);
                Ok(())
            })())?;
        }
    }
}
