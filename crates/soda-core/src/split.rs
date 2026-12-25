//! The workbook's quarterly split: which VAT accounts have bookings.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;

use crate::{
    country::Country,
    error::CoreError,
    layout::{Grid, HEADER_ROWS, Value, text},
    quarter::Quarter,
    vat::Vat,
};

/// The VAT kinds with bookings, by supplier and country.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Split {
    quarter: Option<Quarter>,
    booked: BTreeMap<(String, Country), BTreeSet<Vat>>,
}

impl Split {
    /// Reads the sheet: a list of accounts with their names and tax rates,
    /// and a table with each vendor's share per account.
    pub fn read(grid: &impl Grid) -> Result<Self, CoreError> {
        let (last_row, last_column) = grid.size();
        let header = |wanted: fn(&str) -> bool| {
            (1..=last_row.min(HEADER_ROWS))
                .flat_map(|row| (1..=last_column).map(move |column| (row, column)))
                .find(|&(row, column)| wanted(&text(grid, row, column)))
        };
        let accounts = header(|text| text.starts_with("Tax %"))
            .map(|(row, column)| accounts(grid, row + 1..=last_row, column))
            .ok_or(CoreError::MissingHeader("list of accounts"))?;
        let (head, vendor) =
            header(|text| text == "Vendor").ok_or(CoreError::MissingHeader("column \"Vendor\""))?;
        // The accounts stand above the table's header, which has the period.
        let columns: Vec<(u32, (Country, Vat))> = (vendor + 1..=last_column)
            .filter_map(|column| {
                let account = text(grid, head.checked_sub(1)?, column);
                Some((column, *accounts.get(&account)?))
            })
            .collect();
        let periods: BTreeSet<Option<Quarter>> = columns
            .iter()
            .map(|&(column, _)| period(&text(grid, head, column)))
            .collect();
        let mut booked: BTreeMap<_, BTreeSet<Vat>> = BTreeMap::new();
        for row in head + 1..=last_row {
            let vendor = text(grid, row, vendor);
            if vendor.is_empty() {
                continue;
            }
            for &(column, (country, vat)) in &columns {
                if matches!(grid.content(row, column).value, Value::Number(share) if share > Decimal::ZERO)
                {
                    booked
                        .entry((vendor.clone(), country))
                        .or_default()
                        .insert(vat);
                }
            }
        }
        Ok(Self {
            quarter: periods
                .first()
                .copied()
                .flatten()
                .filter(|_| periods.len() == 1),
            booked,
        })
    }

    /// The quarter the shares are for, if all columns agree.
    pub fn quarter(&self) -> Option<Quarter> {
        self.quarter
    }

    /// The worst case among a vendor's bookings in a country.
    pub fn worst(&self, vendor: &str, country: Country) -> Option<Vat> {
        self.worst_of(vendor, country, |_| true)
    }

    /// The worst case among the bookings that `fits` accepts.
    pub fn worst_of(
        &self,
        vendor: &str,
        country: Country,
        fits: impl Fn(Vat) -> bool,
    ) -> Option<Vat> {
        self.booked
            .get(&(vendor.to_owned(), country))?
            .iter()
            .rev()
            .copied()
            .find(|vat| fits(*vat))
    }
}

/// The accounts of known countries, by number: the first cell of a row is
/// the number, and one before the tax rate names the country and the VAT.
fn accounts(
    grid: &impl Grid,
    rows: impl Iterator<Item = u32>,
    tax: u32,
) -> BTreeMap<String, (Country, Vat)> {
    rows.filter_map(|row| {
        let charged =
            matches!(grid.content(row, tax).value, Value::Number(rate) if rate > Decimal::ZERO);
        let kind = (1..tax).find_map(|column| {
            let name = text(grid, row, column);
            let country = Country::from_code(name.get(..2)?)?;
            Some((country, Vat::from_account(&name, charged)?))
        })?;
        Some((text(grid, row, 1), kind))
    })
    .collect()
}

/// Reads a period such as "3.2026".
fn period(text: &str) -> Option<Quarter> {
    let (number, year) = text.split_once('.')?;
    Quarter::new(year.parse().ok()?, number.parse().ok()?)
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;
    use crate::layout::test_support::Cells;

    fn sheet(second_period: &str) -> Cells {
        Cells::new(
            3,
            &[
                &[
                    "Account",
                    "Name",
                    "Tax % for invoicing",
                    "",
                    "",
                    "",
                    "G/L Account",
                ],
                &[
                    "100",
                    "CZ - intracommunity 21%",
                    "0",
                    "",
                    "",
                    "",
                    "100",
                    "101",
                    "102",
                    "103",
                ],
                &[
                    "101",
                    "CZ - deductable 12%",
                    "0.12",
                    "Supplier",
                    "Vendor",
                    "Currency",
                    "3.2026",
                    second_period,
                    "3.2026",
                    "3.2026",
                ],
                &[
                    "102",
                    "PL - Imports",
                    "",
                    "Acme",
                    "7",
                    "EUR",
                    "0.5",
                    "0.25",
                    "",
                    "0.25",
                ],
                &[
                    "103",
                    "PL - deductable 8%",
                    "0.08",
                    "Bolt",
                    "8",
                    "EUR",
                    "",
                    "1",
                    "1",
                    "-0.1",
                ],
                &[
                    "104",
                    "AT - intracommunity 20%",
                    "0",
                    "Bolt",
                    "8",
                    "GBP",
                    "1",
                ],
            ],
        )
    }

    fn vat(percent: u8, charged: bool) -> Result<Vat> {
        Vat::new(percent.into(), charged).context("not a rate")
    }

    #[test]
    fn test_split_takes_the_worst_case() -> Result<()> {
        let split = Split::read(&sheet("3.2026"))?;
        assert_eq!(split.quarter(), Quarter::new(2026, 3));
        assert_eq!(split.worst("7", Country::Cz), Some(vat(21, false)?));
        assert_eq!(split.worst("7", Country::Pl), Some(vat(8, true)?));
        assert_eq!(
            split.worst("8", Country::Pl),
            Some(Vat::IMPORT),
            "a negative share is a correction"
        );
        assert_eq!(
            split.worst("8", Country::Cz),
            Some(vat(21, false)?),
            "every currency of the vendor counts"
        );
        assert_eq!(split.worst("7", Country::Fr), None);
        assert_eq!(split.worst("9", Country::Cz), None);
        let charged = split.worst_of("7", Country::Cz, |vat| {
            vat.kind() == crate::vat::VatKind::Charged
        });
        assert_eq!(charged, Some(vat(12, true)?));
        Ok(())
    }

    #[test]
    fn test_split_knows_no_quarter_if_columns_disagree() -> Result<()> {
        assert_eq!(Split::read(&sheet("2.2026"))?.quarter(), None);
        Ok(())
    }

    #[test]
    fn test_split_needs_both_tables() {
        assert_eq!(
            Split::read(&Cells::new(1, &[&["Vendor"]])),
            Err(CoreError::MissingHeader("list of accounts"))
        );
        assert_eq!(
            Split::read(&Cells::new(1, &[&["Tax % for invoicing"]])),
            Err(CoreError::MissingHeader("column \"Vendor\""))
        );
    }
}
