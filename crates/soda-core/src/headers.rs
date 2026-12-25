//! Finds a sheet's columns by their headers.

use std::collections::HashMap;

use crate::{check::header, error::CoreError, layout::Grid};

/// The first column of each header.
pub(crate) struct Headers(HashMap<String, u32>);

impl Headers {
    /// The headers in a row.
    pub(crate) fn read(grid: &impl Grid, row: u32) -> Self {
        let (_, last_column) = grid.size();
        let mut headers = HashMap::new();
        for column in 1..=last_column {
            headers.entry(header(grid, row, column)).or_insert(column);
        }
        Self(headers)
    }

    /// The column with this header.
    pub(crate) fn find(&self, name: &str) -> Option<u32> {
        self.0.get(name).copied()
    }

    /// The column with this header, or an error that names it.
    pub(crate) fn named(&self, name: &str) -> Result<u32, CoreError> {
        self.find(name)
            .ok_or_else(|| CoreError::NoColumn(name.to_owned()))
    }

    /// The latest year's column of a header that ends with a year.
    pub(crate) fn latest(&self, start: &str) -> Result<u32, CoreError> {
        self.latest_of(start).map(|(_, column)| column)
    }

    /// That column's year.
    pub(crate) fn latest_year(&self, start: &str) -> Result<u16, CoreError> {
        self.latest_of(start).map(|(year, _)| year)
    }

    fn latest_of(&self, start: &str) -> Result<(u16, u32), CoreError> {
        self.0
            .iter()
            .filter_map(|(header, column)| {
                let year: u16 = header.strip_prefix(start)?.trim().parse().ok()?;
                Some((year, *column))
            })
            .max()
            .ok_or_else(|| CoreError::NoColumn(format!("{start} with a year")))
    }
}
