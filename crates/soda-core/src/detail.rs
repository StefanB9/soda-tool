//! The figures per country and VAT kind: which column holds which.

use crate::{
    country::Country,
    error::CoreError,
    layout::{Grid, quarter_header, text},
    vat::Vat,
};

/// A column for one quarter, country and kind of VAT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailColumn {
    /// The column, counted from 1.
    pub column: u32,
    /// The quarter, 1 to 4.
    pub quarter: u8,
    /// The country.
    pub country: Country,
    /// The kind of VAT.
    pub vat: Vat,
    /// The column's header, as the user knows it.
    pub header: String,
}

/// Every such column of the sheet with the manual figures.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DetailColumns(Vec<DetailColumn>);

impl DetailColumns {
    /// Finds the columns: the header row says the VAT, and the rows above
    /// it the quarter and the country.
    pub fn read(grid: &impl Grid) -> Result<Self, CoreError> {
        let (head, first_quarter) = quarter_header(grid)?;
        let (_, last_column) = grid.size();
        let place = |column| {
            let above = |row| text(grid, row, column);
            let quarter = (1..head).find_map(|row| quarter(&above(row)))?;
            let country = (1..head).find_map(|row| Country::from_code(&above(row)))?;
            Some((column, quarter, country))
        };
        // The sheet repeats the headers further right, over calculated
        // shares; the figures are the first block without a gap.
        let columns = (first_quarter + 4..=last_column)
            .map(place)
            .skip_while(Option::is_none)
            .map_while(|place| place)
            .filter_map(|(column, quarter, country)| {
                let header = text(grid, head, column);
                Some(DetailColumn {
                    column,
                    quarter,
                    country,
                    vat: Vat::from_header(&header)?,
                    header,
                })
            })
            .collect();
        Ok(Self(columns))
    }

    /// The columns, from left to right.
    pub fn iter(&self) -> impl Iterator<Item = &DetailColumn> {
        self.0.iter()
    }

    /// The column for a kind of VAT. A country without a column of its own
    /// for imports has them in the one without VAT.
    pub fn find(&self, quarter: u8, country: Country, vat: Vat) -> Option<&DetailColumn> {
        let of_country = || {
            self.0
                .iter()
                .filter(move |column| column.quarter == quarter && column.country == country)
        };
        of_country()
            .find(|column| column.vat == vat)
            .or_else(|| of_country().find(|column| vat == Vat::IMPORT && column.vat.rate() == 0))
    }
}

/// Reads "Q1" to "Q4".
fn quarter(text: &str) -> Option<u8> {
    let number = text.strip_prefix('Q')?.parse().ok()?;
    (1..=4).contains(&number).then_some(number)
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;
    use crate::layout::test_support::Cells;

    fn sheet() -> Cells {
        let pad = ["", "", "", "", ""];
        let row = |start: [&'static str; 5], rest: [&'static str; 8]| {
            start.into_iter().chain(rest).collect::<Vec<_>>()
        };
        let rows = [
            row(pad, ["PL", "PL", "PL", "GB", "GB", "PL", "", "PL"]),
            row(pad, ["Q1", "Q1", "Q1", "Q1", "Q1", "Q2", "", "Q3"]),
            row(
                ["Description", "Q1", "Q2", "Q3", "Q4"],
                ["0", "0%/8%", "0.08", "0% Imp", "0", "0.08", "Share", "0.08"],
            ),
        ];
        let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
        Cells::new(4, &rows)
    }

    #[test]
    fn test_detail_columns_find_quarter_country_and_vat() -> Result<()> {
        let columns = DetailColumns::read(&sheet())?;
        assert_eq!(columns.iter().count(), 6, "the block ends at a gap");
        let find = |quarter, country, vat| {
            columns
                .find(quarter, country, vat)
                .map(|column| (column.column, column.header.as_str()))
        };
        let charged = Vat::new(8.into(), true).context("8 %")?;
        let free = Vat::new(0.into(), false).context("0 %")?;
        assert_eq!(find(1, Country::Pl, charged), Some((8, "0.08")));
        assert_eq!(find(2, Country::Pl, charged), Some((11, "0.08")));
        assert_eq!(find(1, Country::Pl, Vat::IMPORT), Some((6, "0")));
        assert_eq!(find(1, Country::Gb, Vat::IMPORT), Some((9, "0% Imp")));
        assert_eq!(find(1, Country::Gb, free), Some((10, "0")));
        assert_eq!(find(2, Country::Gb, free), None);
        assert_eq!(find(1, Country::Gb, charged), None);
        Ok(())
    }

    #[test]
    fn test_detail_columns_need_the_header_row() {
        assert_eq!(
            DetailColumns::read(&Cells::new(1, &[&["Q1", "Q2"]])),
            Err(CoreError::MissingHeader("row with Q1 to Q4"))
        );
    }
}
