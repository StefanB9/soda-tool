//! A sheet's cells, as the rules see them.

use anyhow::{Context, Result};
use soda_core::{Content, Formula, Grid, KnownSuppliers, SUPPLIER_SHEETS, Value};
use soda_excel::{CellRef, Cells, StoredFormula, StoredValue, Workbook};
use tracing::warn;

/// A sheet's cells, as the rules see them.
pub(crate) struct Sheet {
    cells: Cells,
    size: (u32, u32),
}

impl Sheet {
    /// Finds the sheet's size.
    pub(crate) fn new(cells: Cells) -> Self {
        let size = cells.iter().fold((0, 0), |(row, column), (at, _)| {
            (row.max(at.row()), column.max(at.column()))
        });
        Self { cells, size }
    }
}

impl Grid for Sheet {
    fn content(&self, row: u32, column: u32) -> Content {
        let cell = CellRef::new(row, column)
            .ok()
            .and_then(|at| self.cells.get(at));
        let Some(cell) = cell else {
            return Content::default();
        };
        Content {
            value: match &cell.value {
                None => Value::Empty,
                Some(StoredValue::Number(number)) => Value::Number(*number),
                Some(StoredValue::Text(text)) => Value::Text(text.clone()),
                Some(StoredValue::Error(code)) => Value::Error(code.clone()),
                Some(StoredValue::Bool(_)) => Value::Other,
            },
            formula: cell.formula.as_ref().map(|formula| match formula {
                StoredFormula::Own(text) => Formula::Own(text.clone()),
                StoredFormula::Shared => Formula::Shared,
            }),
        }
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }
}

/// A sheet by its name.
pub(crate) fn sheet(workbook: &Workbook, name: &str) -> Result<Sheet> {
    workbook
        .cells(name)
        .map(Sheet::new)
        .with_context(|| format!("cannot use the sheet \"{name}\""))
}

/// The suppliers of the sheets that list them. They only help to fill
/// something in, so a workbook without these sheets can be used as well.
pub(crate) fn known_suppliers(workbook: &Workbook) -> KnownSuppliers {
    let mut known = KnownSuppliers::default();
    for name in SUPPLIER_SHEETS {
        let added = sheet(workbook, name).and_then(|sheet| Ok(known.add(&sheet)?));
        if let Err(error) = added {
            warn!(sheet = name, error = format!("{error:#}"), "no suppliers");
        }
    }
    known
}
