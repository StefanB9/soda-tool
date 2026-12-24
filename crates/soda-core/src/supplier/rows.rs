//! The workbook rows that take their figures from supplier reports.

use std::{collections::BTreeMap, ops::RangeInclusive};

use super::period::split_period;
use crate::{
    detail::DetailColumns,
    error::CoreError,
    layout::{Content, Grid, Value, quarter_header, text},
    row::{Figure, RowKey},
};

/// A row with figures per country and VAT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupplierRow {
    /// The row's number in the sheet.
    pub row: u32,
    /// Its lasting identity.
    pub key: RowKey,
    /// The supplier's name.
    pub supplier: String,
    /// The supplier's number in the quarterly split.
    pub vendor: String,
    /// The currency the row is kept in.
    pub currency: String,
    /// The description without a period: rows for the parts of a year share
    /// it.
    pub name: String,
    /// The months the row is for.
    pub months: RangeInclusive<u8>,
    /// The figures by column; empty cells are left out.
    pub figures: BTreeMap<u32, Figure>,
}

/// Reads the rows that add up their figures per country, except those that
/// calculate them from other rows.
pub fn read_supplier_rows(
    grid: &impl Grid,
    columns: &DetailColumns,
) -> Result<Vec<SupplierRow>, CoreError> {
    let (head, _) = quarter_header(grid)?;
    let (last_row, last_column) = grid.size();
    let find = |header: &str, name| {
        (1..=last_column)
            .find(|&column| text(grid, head, column).eq_ignore_ascii_case(header))
            .ok_or(CoreError::MissingHeader(name))
    };
    let supplier_id = find("S_ID", "column \"S_ID\"")?;
    let supplier = find("Supplier", "column \"Supplier\"")?;
    let description = find("Description", "column \"Description\"")?;
    let vendor = find("SAP Number", "column \"SAP Number\"")?;
    let currency = find("currency", "column \"currency\"")?;
    let source = find("SAP or Supplier", "column \"SAP or Supplier\"")?;
    let rows = (head + 1..=last_row)
        .filter(|&row| text(grid, row, source) == "Supplier")
        .filter_map(|row| {
            let figures: BTreeMap<u32, Figure> = columns
                .iter()
                .map(|column| (column.column, figure(grid.content(row, column.column))))
                .filter(|(_, figure)| *figure != Figure::Empty)
                .collect();
            if is_calculated(columns, &figures) {
                return None;
            }
            let description = text(grid, row, description);
            let (name, months) = split_period(&description);
            Some(SupplierRow {
                row,
                key: RowKey {
                    supplier_id: text(grid, row, supplier_id),
                    description,
                },
                supplier: text(grid, row, supplier),
                vendor: text(grid, row, vendor),
                currency: text(grid, row, currency),
                name,
                months,
                figures,
            })
        })
        .collect();
    Ok(rows)
}

/// True if every figure of some quarter is out of reach: such a row adds up
/// others.
fn is_calculated(columns: &DetailColumns, figures: &BTreeMap<u32, Figure>) -> bool {
    (1..=4).any(|quarter| {
        let mut of_quarter = columns
            .iter()
            .filter(|column| column.quarter == quarter)
            .peekable();
        of_quarter.peek().is_some()
            && of_quarter.all(|column| figures.get(&column.column) == Some(&Figure::Protected))
    })
}

/// A cell that only ever holds a typed amount.
fn figure(content: Content) -> Figure {
    match (content.formula, content.value) {
        (None, Value::Empty) => Figure::Empty,
        (None, Value::Number(number)) => Figure::Number(number),
        (None, Value::Text(text)) if text.trim().is_empty() => Figure::Empty,
        (Some(_), _) | (None, Value::Text(_) | Value::Error(_) | Value::Other) => Figure::Protected,
    }
}
