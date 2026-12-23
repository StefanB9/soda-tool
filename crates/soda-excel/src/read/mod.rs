//! Reads the cells of a worksheet part.

mod strings;
#[cfg(test)]
mod tests;

use anyhow::Result;
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use rust_decimal::Decimal;

pub(crate) use self::strings::strings;
use crate::{
    cell::{CellRef, StoredCell, StoredFormula, StoredValue},
    error::ExcelError,
    xml::{attribute, content, damaged, position},
};

/// A sheet's cells that hold a value or a formula, in file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cells {
    cells: Vec<(CellRef, StoredCell)>,
}

impl Cells {
    /// A cell's content; `None` if it is empty.
    pub fn get(&self, cell: CellRef) -> Option<&StoredCell> {
        let index = self.cells.binary_search_by_key(&cell, |(at, _)| *at).ok()?;
        self.cells.get(index).map(|(_, cell)| cell)
    }

    /// Every cell, by row, then column.
    pub fn iter(&self) -> impl Iterator<Item = (CellRef, &StoredCell)> {
        self.cells.iter().map(|(at, cell)| (*at, cell))
    }
}

/// A cell being read.
struct Current {
    at: CellRef,
    kind: String,
    /// The raw value, or the text of an inline string.
    text: Option<String>,
    formula: Option<StoredFormula>,
}

/// Reads a worksheet's XML; `strings` is the workbook's shared text table.
pub(crate) fn cells(xml: &str, strings: &[String]) -> Result<Cells> {
    let mut reader = Reader::from_str(xml);
    let mut cells = Vec::new();
    let mut inside = false;
    let (mut row, mut column) = (0, 0);
    let mut current: Option<Current> = None;
    // Where the content of the `v`, `t` or `f` being read starts.
    let mut start = 0;
    let mut own_formula = false;
    loop {
        let before = position(&reader)?;
        let event = reader.read_event().map_err(damaged)?;
        match &event {
            Event::Start(tag) | Event::Empty(tag) => {
                let empty = matches!(event, Event::Empty(_));
                match tag.local_name().as_ref() {
                    "sheetData" => inside = !empty,
                    "row" if inside => {
                        row = match attribute(tag, "r")? {
                            Some(text) => text.parse().map_err(damaged)?,
                            None => row + 1,
                        };
                        column = 0;
                    }
                    "c" if inside => {
                        let cell = open(tag, row, column + 1)?;
                        column = cell.at.column();
                        current = (!empty).then_some(cell);
                    }
                    "f" => {
                        own_formula =
                            !empty && attribute(tag, "t")?.is_none_or(|kind| kind == "normal");
                        if let Some(cell) = &mut current {
                            cell.formula = Some(StoredFormula::Shared);
                        }
                    }
                    _ => {}
                }
                start = position(&reader)?;
            }
            Event::End(tag) => match (tag.local_name().as_ref(), &mut current) {
                ("sheetData", _) => break,
                ("f", Some(cell)) if own_formula => {
                    cell.formula = Some(StoredFormula::Own(content(xml, start..before)?));
                }
                ("v" | "t", Some(cell)) => {
                    let text = content(xml, start..before)?;
                    cell.text.get_or_insert_default().push_str(&text);
                }
                ("c", _) => {
                    if let Some(cell) = current.take() {
                        let at = cell.at;
                        let cell = close(cell, strings)?;
                        if cell != StoredCell::default() {
                            cells.push((at, cell));
                        }
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    // Excel writes cells in order; the search relies on it.
    if !cells.is_sorted_by_key(|(at, _)| *at) {
        cells.sort_by_key(|(at, _)| *at);
    }
    Ok(Cells { cells })
}

/// Starts a cell; without a reference it is the next one in its row.
fn open(tag: &BytesStart<'_>, row: u32, next_column: u32) -> Result<Current> {
    let at = match attribute(tag, "r")? {
        Some(text) => text.parse().map_err(damaged)?,
        None => CellRef::new(row, next_column)?,
    };
    Ok(Current {
        at,
        kind: attribute(tag, "t")?.unwrap_or_default().into_owned(),
        text: None,
        formula: None,
    })
}

fn close(cell: Current, strings: &[String]) -> Result<StoredCell> {
    let at = cell.at;
    let value = match (cell.text, cell.kind.as_str()) {
        (None, _) => None,
        (Some(text), "s") => {
            let index: usize = text.parse().map_err(damaged)?;
            let shared = strings
                .get(index)
                .ok_or_else(|| ExcelError::Damaged(format!("{at} has no text {index}")))?;
            Some(StoredValue::Text(shared.clone()))
        }
        (Some(text), "str" | "inlineStr") => Some(StoredValue::Text(strings::decode(&text))),
        // A date in ISO form; Excel itself writes dates as numbers.
        (Some(text), "d") => Some(StoredValue::Text(text)),
        (Some(text), "b") => Some(StoredValue::Bool(text == "1" || text == "true")),
        (Some(text), "e") => Some(StoredValue::Error(text)),
        (Some(text), _) => Some(number(text, at)?),
    };
    Ok(StoredCell {
        value,
        formula: cell.formula,
    })
}

/// Reads a number the way Excel shows it. The file holds binary numbers with
/// 17 digits, so 0.07 is written 7.0000000000000007E-2; the shortest text
/// for the same binary number is the one that was entered.
fn number(text: String, at: CellRef) -> Result<StoredValue> {
    let binary: f64 = text
        .trim()
        .parse()
        .map_err(|_| ExcelError::Damaged(format!("{at} holds \"{text}\" as a number")))?;
    Ok(match binary.to_string().parse::<Decimal>() {
        Ok(number) => StoredValue::Number(number),
        Err(_) => StoredValue::Error(text),
    })
}
