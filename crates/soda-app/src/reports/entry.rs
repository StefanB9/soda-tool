//! One line of the report review.

use rust_decimal::Decimal;
use soda_core::{CellState, Open, PlannedCell};

use crate::{
    session::{Tab, change},
    text,
};

/// The state of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryState {
    /// The user has to say which supplier the report is from.
    NoSupplier,
    /// The report's places in the workbook are only suggested.
    Unconfirmed,
    /// Something is missing before the supplier can be filled.
    Open,
    /// The cell could be filled once nothing is open.
    Waiting,
    /// The cell is empty and can be filled.
    Ready,
    /// The cell has another figure.
    Differs,
    /// The cell has the report's figure.
    Same,
    /// Another VAT column of the country has a figure.
    Elsewhere,
    /// The cell has a formula or a text.
    Protected,
    /// The workbook has a figure that no report explains.
    Unexplained,
}

/// What an entry is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Item {
    /// A whole report, by its position.
    File(usize),
    /// Something that is missing.
    Open(Open),
    /// A cell with its figure from the reports.
    Cell(PlannedCell),
    /// A cell, by row and column, that no report explains.
    Unexplained(u32, u32, Option<Decimal>),
}

/// An entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// What it is about.
    pub(crate) item: Item,
    /// Its state.
    pub(crate) state: EntryState,
    /// The supplier's number in the workbook, if it is known.
    pub(crate) supplier_id: Option<String>,
    /// The supplier's name, or else the file's.
    pub(crate) supplier: String,
    /// The row's description, or what is missing.
    pub(crate) description: String,
    /// The country's code; "" if there is none.
    pub(crate) country: &'static str,
    /// The header of the VAT column.
    pub(crate) vat: String,
    /// The change from the quarter before, in percent.
    pub(crate) change: Option<Decimal>,
    /// The user may tick it.
    pub(crate) fillable: bool,
    /// The figure will be written.
    pub(crate) ticked: bool,
}

impl Entry {
    /// An entry without a figure.
    fn new(item: Item, state: EntryState, supplier_id: Option<&str>, supplier: &str) -> Self {
        Self {
            item,
            state,
            supplier_id: supplier_id.map(str::to_owned),
            supplier: supplier.to_owned(),
            description: String::new(),
            country: "",
            vat: String::new(),
            change: None,
            fillable: false,
            ticked: false,
        }
    }

    /// A report that needs the user; `supplier` is its number and name.
    pub(super) fn file(index: usize, file: &str, supplier: Option<(&str, &str)>) -> Self {
        let item = Item::File(index);
        let Some((id, supplier)) = supplier else {
            return Self {
                description: "Choose the supplier of this report".to_owned(),
                ..Self::new(item, EntryState::NoSupplier, None, file)
            };
        };
        Self {
            // A supplier can have several reports.
            description: format!("Check {file}"),
            ..Self::new(item, EntryState::Unconfirmed, Some(id), supplier)
        }
    }

    /// Something that is missing.
    pub(super) fn open(open: Open, supplier_id: &str, supplier: &str) -> Self {
        Self {
            description: open_text(&open),
            country: match &open {
                Open::Vat(key) => key.country.code(),
                _ => "",
            },
            ..Self::new(
                Item::Open(open),
                EntryState::Open,
                Some(supplier_id),
                supplier,
            )
        }
    }

    /// A cell; the caller adds its row and column in words.
    pub(super) fn cell(
        cell: PlannedCell,
        supplier_id: &str,
        supplier: &str,
        fillable: bool,
    ) -> Self {
        let state = match cell.state {
            CellState::Empty if fillable => EntryState::Ready,
            CellState::Empty => EntryState::Waiting,
            CellState::Same => EntryState::Same,
            CellState::Differs => EntryState::Differs,
            CellState::Elsewhere => EntryState::Elsewhere,
            CellState::Protected => EntryState::Protected,
        };
        Self {
            country: cell.key.country.code(),
            change: cell
                .previous
                .and_then(|previous| change(previous, cell.amount)),
            fillable: fillable
                && matches!(
                    state,
                    EntryState::Ready | EntryState::Differs | EntryState::Elsewhere
                ),
            ..Self::new(Item::Cell(cell), state, Some(supplier_id), supplier)
        }
    }

    /// A cell that no report explains.
    pub(super) fn unexplained(
        row: u32,
        column: u32,
        amount: Option<Decimal>,
        supplier_id: &str,
        supplier: &str,
    ) -> Self {
        Self::new(
            Item::Unexplained(row, column, amount),
            EntryState::Unexplained,
            Some(supplier_id),
            supplier,
        )
    }

    /// Everything the search looks through, in lower case.
    pub(super) fn search_text(&self) -> String {
        let Self {
            supplier,
            description,
            country,
            vat,
            ..
        } = self;
        format!("{supplier} {description} {country} {vat}").to_lowercase()
    }

    /// True if the entry belongs in the list.
    pub(crate) fn is_in(&self, tab: Tab) -> bool {
        match tab {
            Tab::ToDo => matches!(
                self.state,
                EntryState::NoSupplier
                    | EntryState::Unconfirmed
                    | EntryState::Open
                    | EntryState::Elsewhere
                    | EntryState::Protected
                    | EntryState::Unexplained
            ),
            Tab::Ready => self.state == EntryState::Ready,
            Tab::Differs => self.state == EntryState::Differs,
            Tab::Same => self.state == EntryState::Same,
            Tab::All => true,
        }
    }
}

/// What is missing, and what to do about it.
fn open_text(open: &Open) -> String {
    match open {
        Open::Total(_) => "The report's lines don't add up to its own total".to_owned(),
        Open::Year(_, year) => format!("The report is for {year}"),
        Open::Months(_, months) => format!("The report has nothing for {}", text::months(months)),
        Open::Group(_, group) if group.is_empty() => "Choose the row for this report".to_owned(),
        Open::Group(_, group) => format!("Choose the row for the product group \"{group}\""),
        Open::Country(_, place) => format!("\"{place}\" has no columns in the workbook"),
        Open::Row(name, month) => {
            let month = text::months(&[*month]);
            if name.is_empty() {
                format!("The workbook has no row for {month}")
            } else {
                format!("The workbook has no row \"{name}\" for {month}")
            }
        }
        Open::Currency(_, row) => {
            format!("Row {row} is kept in another currency than the report")
        }
        Open::Vat(key) => format!("Choose the VAT column for {}", key.country.code()),
    }
}
