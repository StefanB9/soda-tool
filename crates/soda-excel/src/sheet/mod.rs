//! Changes cells in a worksheet part without rewriting the rest of it.

mod formula;
mod insert;
mod output;
mod render;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Iter},
    iter::Peekable,
    ops::RangeInclusive,
};

use anyhow::Result;
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};

use self::{formula::Formula, output::Output};
use crate::{
    cell::{CellRange, CellRef, CellValue},
    error::ExcelError,
    xml::{Tag, attribute, damaged, position, prefix, with_attribute},
};

/// The worksheet's XML with `edits` applied; `sheet` names it in errors.
///
/// The text is copied as it is up to each change, so whatever is not edited
/// stays the same to the byte.
pub(crate) fn patch(
    sheet: &str,
    xml: &str,
    edits: &BTreeMap<CellRef, CellValue>,
) -> Result<String> {
    check_values(sheet, edits)?;
    let mut patcher = Patcher {
        sheet,
        edits,
        pending: edits.iter().peekable(),
        output: Output::new(xml, edits.len() * 64),
        prefix: String::new(),
        column_styles: Vec::new(),
        filled: Vec::new(),
        replaced: BTreeSet::new(),
        row: None,
        cell: None,
        last_row: 0,
        state: State::Before,
    };
    patcher.run()?;
    patcher.check_filled_ranges()?;
    patcher.check_replaced()?;
    Ok(patcher.output.finish())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Before,
    Inside,
    After,
}

struct Row {
    number: u32,
    style: Option<String>,
    last_column: u32,
}

struct Cell {
    at: CellRef,
    start: usize,
    style: Option<String>,
    formula: Formula,
}

struct Patcher<'a> {
    sheet: &'a str,
    edits: &'a BTreeMap<CellRef, CellValue>,
    /// The edits not yet written, in file order.
    pending: Peekable<Iter<'a, CellRef, CellValue>>,
    output: Output<'a>,
    prefix: String,
    column_styles: Vec<(RangeInclusive<u32>, String)>,
    /// Ranges filled by one formula in their first cell; the other cells
    /// look like plain values.
    filled: Vec<CellRange>,
    /// Cells whose formula was the one to replace.
    replaced: BTreeSet<CellRef>,
    row: Option<Row>,
    cell: Option<Cell>,
    last_row: u32,
    state: State,
}

impl Patcher<'_> {
    fn run(&mut self) -> Result<()> {
        let mut reader = Reader::from_str(self.output.xml);
        let mut start = 0;
        loop {
            let event = reader.read_event().map_err(damaged)?;
            let end = position(&reader)?;
            match &event {
                Event::Start(tag) => self.open(tag, Tag::Open, start, end)?,
                Event::Empty(tag) => self.open(tag, Tag::Empty, start, end)?,
                Event::End(tag) if self.state == State::Inside => match tag.local_name().as_ref() {
                    "c" => self.end_cell(end)?,
                    "f" => self.end_formula(start)?,
                    "row" => self.end_row(start),
                    "sheetData" => {
                        self.insert_rows(u32::MAX, start);
                        self.state = State::After;
                    }
                    _ => {}
                },
                Event::Eof => break,
                _ => {}
            }
            start = end;
        }
        if self.state == State::After {
            Ok(())
        } else {
            Err(ExcelError::Damaged(format!("{} has no complete cell data", self.sheet)).into())
        }
    }

    fn open(&mut self, tag: &BytesStart<'_>, ending: Tag, start: usize, end: usize) -> Result<()> {
        match (self.state, tag.local_name().as_ref()) {
            (State::Before, "dimension") => self.dimension(tag, ending, start, end)?,
            (State::Before, "col") => {
                if let Some(style) = attribute(tag, "style")? {
                    let columns = number(tag, "min")?..=number(tag, "max")?;
                    self.column_styles.push((columns, style.into_owned()));
                }
            }
            (State::Before, "sheetData") => {
                prefix(tag.name().0).clone_into(&mut self.prefix);
                self.state = State::Inside;
                if ending == Tag::Empty {
                    let rows = self.rows_before(u32::MAX);
                    if !rows.is_empty() {
                        let open = with_attribute(tag, "", None, Tag::Open)?;
                        let text = format!("{open}{rows}</{}>", tag.name().0);
                        self.output.replace(start, end, &text);
                    }
                    self.state = State::After;
                }
            }
            (State::Inside, "row") => self.start_row(tag, ending, start, end)?,
            (State::Inside, "c") => {
                self.start_cell(tag, start)?;
                if ending == Tag::Empty {
                    self.end_cell(end)?;
                }
            }
            (State::Inside, "f") => self.formula(tag, ending, end)?,
            _ => {}
        }
        Ok(())
    }

    /// Extends the used range to the cells that get a value.
    fn dimension(
        &mut self,
        tag: &BytesStart<'_>,
        ending: Tag,
        start: usize,
        end: usize,
    ) -> Result<()> {
        let Some(old) = attribute(tag, "ref")? else {
            return Ok(());
        };
        let old: CellRange = old.parse().map_err(damaged)?;
        let new = self
            .edits
            .iter()
            .filter(|(_, value)| **value != CellValue::Empty)
            .fold(old, |range, (&cell, _)| range.including(cell));
        if new != old {
            let text = with_attribute(tag, "ref", Some(&new.to_string()), ending)?;
            self.output.replace(start, end, &text);
        }
        Ok(())
    }

    fn start_row(
        &mut self,
        tag: &BytesStart<'_>,
        ending: Tag,
        start: usize,
        end: usize,
    ) -> Result<()> {
        let number = match attribute(tag, "r")? {
            Some(text) => text.parse().map_err(damaged)?,
            None => self.last_row + 1,
        };
        self.last_row = number;
        self.insert_rows(number, start);
        let custom =
            attribute(tag, "customFormat")?.is_some_and(|flag| flag == "1" || flag == "true");
        let style = if custom { attribute(tag, "s")? } else { None };
        let mut row = Row {
            number,
            style: style.map(std::borrow::Cow::into_owned),
            last_column: 0,
        };
        let edited = self.next_edit().is_some_and(|cell| cell.row() == number);
        if ending == Tag::Empty {
            let cells = self.cells_before(&mut row, u32::MAX);
            if !cells.is_empty() {
                let open = with_attribute(tag, "spans", None, Tag::Open)?;
                let text = format!("{open}{cells}</{}>", tag.name().0);
                self.output.replace(start, end, &text);
            }
            return Ok(());
        }
        if edited {
            // `spans` is an optional hint that a new cell could make wrong.
            let text = with_attribute(tag, "spans", None, Tag::Open)?;
            self.output.replace(start, end, &text);
        }
        self.row = Some(row);
        Ok(())
    }

    fn end_row(&mut self, start: usize) {
        if let Some(mut row) = self.row.take() {
            let cells = self.cells_before(&mut row, u32::MAX);
            self.output.insert(start, &cells);
        }
    }

    fn start_cell(&mut self, tag: &BytesStart<'_>, start: usize) -> Result<()> {
        let Some(mut row) = self.row.take() else {
            return Err(ExcelError::Damaged("a cell is outside a row".to_owned()).into());
        };
        let at = match attribute(tag, "r")? {
            Some(text) => text.parse().map_err(damaged)?,
            None => CellRef::new(row.number, row.last_column + 1)?,
        };
        row.last_column = at.column();
        let cells = self.cells_before(&mut row, at.column());
        self.output.insert(start, &cells);
        self.cell = Some(Cell {
            at,
            start,
            style: attribute(tag, "s")?.map(std::borrow::Cow::into_owned),
            formula: Formula::None,
        });
        self.row = Some(row);
        Ok(())
    }

    fn end_cell(&mut self, end: usize) -> Result<()> {
        let Some(cell) = self.cell.take() else {
            return Ok(());
        };
        let Some((_, value)) = self.pending.next_if(|(at, _)| **at == cell.at) else {
            return Ok(());
        };
        match cell.formula {
            Formula::None => {}
            Formula::Expected => {
                self.replaced.insert(cell.at);
            }
            Formula::Own(_) | Formula::Protected => {
                return Err(self.formula_error(cell.at).into());
            }
        }
        let text = render::cell(&self.prefix, cell.at, cell.style.as_deref(), value);
        self.output.replace(cell.start, end, &text);
        Ok(())
    }

    fn next_edit(&mut self) -> Option<CellRef> {
        self.pending.peek().map(|(cell, _)| **cell)
    }
}

/// Refuses texts and formulas that Excel could not read back.
fn check_values(sheet: &str, edits: &BTreeMap<CellRef, CellValue>) -> Result<(), ExcelError> {
    for (&cell, value) in edits {
        let sheet = || sheet.to_owned();
        match value {
            CellValue::Text(text) if !render::is_valid_text(text) => {
                return Err(ExcelError::InvalidText {
                    sheet: sheet(),
                    cell,
                });
            }
            CellValue::Formula { text, .. } if !render::is_valid_formula(text) => {
                return Err(ExcelError::InvalidFormula {
                    sheet: sheet(),
                    cell,
                });
            }
            _ => {}
        }
    }
    Ok(())
}

fn number(tag: &BytesStart<'_>, name: &str) -> Result<u32> {
    let text = attribute(tag, name)?
        .ok_or_else(|| ExcelError::Damaged(format!("a column has no {name}")))?;
    Ok(text.parse().map_err(damaged)?)
}
