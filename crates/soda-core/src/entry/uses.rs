//! Finds formulas that use a row.

use std::collections::{BTreeMap, BTreeSet};

use super::check::column_name;
use crate::{
    check::CONDITIONS,
    layout::{Formula, Grid},
    references::rows_used,
};

/// The cells of other rows whose formulas use some rows.
pub(super) fn uses(
    grid: &impl Grid,
    first_row: u32,
    rows: &BTreeSet<u32>,
) -> BTreeMap<u32, Vec<String>> {
    let mut found: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    if rows.is_empty() {
        return found;
    }
    let (last_row, last_column) = grid.size();
    for row in first_row..=last_row {
        for column in 1..=last_column {
            let Some(Formula::Own(formula)) = grid.content(row, column).formula else {
                continue;
            };
            let named: BTreeSet<u32> = rows_used(&formula, CONDITIONS).into_iter().collect();
            for used in named.intersection(rows).filter(|used| **used != row) {
                let cell = format!("{}{row}", column_name(column));
                found.entry(*used).or_default().push(cell);
            }
        }
    }
    found
}
