//! The workbook's conditions as a contract would state them.

use std::collections::BTreeSet;

use rust_decimal::Decimal;

use super::{Contract, Offer};
use crate::{
    calculate::{Invoicing, Level, Unit},
    check::{head_row, is_active, is_condition, number},
    error::CoreError,
    headers::Headers,
    layout::{Grid, Value, text},
    output::OutputKind,
    suggest::{NameMatch, compare_names},
};

/// Excel's fractions are not exact; no contract has more digits.
const DIGITS: u32 = 6;

/// A condition of the workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractRow {
    /// Its row in the conditions sheet.
    pub row: u32,
    /// Its number.
    pub id: String,
    /// Its supplier.
    pub supplier: String,
    /// Its description.
    pub description: String,
    /// Which figures it is matched with, often its products.
    pub identifier: String,
    /// It counts towards the results.
    pub counts: bool,
    /// What is granted, if that is clear.
    pub offer: Option<Offer>,
    /// Its currency.
    pub currency: String,
    /// When it is invoiced.
    pub invoicing: Option<Invoicing>,
    /// Price reduction or service.
    pub kind: Option<OutputKind>,
    /// The share rises evenly between two levels.
    pub interpolated: bool,
    /// "permanent" or "only" with a year.
    pub validity: String,
}

impl ContractRow {
    /// What identifies it: its number, or else what it is for.
    pub fn member(&self) -> String {
        if self.id.is_empty() {
            format!("{}: {}", self.description, self.identifier)
        } else {
            self.id.clone()
        }
    }
}

/// The conditions of a workbook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractBook {
    /// The conditions, from top to bottom.
    pub rows: Vec<ContractRow>,
}

impl ContractBook {
    /// The names of the suppliers in order.
    pub fn suppliers(&self) -> Vec<&str> {
        let names: BTreeSet<&str> = self.rows.iter().map(|row| row.supplier.as_str()).collect();
        names.into_iter().collect()
    }
}

/// Reads the conditions sheet.
pub fn read_contract_book(grid: &impl Grid) -> Result<ContractBook, CoreError> {
    let head = head_row(grid)?;
    let headers = Headers::read(grid, head);
    let id = headers.named("Condition ID")?;
    let supplier = headers.named("Supplier (manual)")?;
    let description = headers.named("Description (on JV)")?;
    let identifier = headers.named("Identifier (for match only)")?;
    let currency = headers.named("Currency (manual)")?;
    let invoicing = headers.named("Invoicing")?;
    let kind = headers.named("Considered as…")?;
    let validity = headers.named("Validity")?;
    let agreement = headers.named("status of agreement (categorisation)")?;
    let excluded = headers.named("Condition to be not considered")?;
    let levels_in = headers.named("Levels in € / %")?;
    let interpolation = headers.named("Interpolation")?;
    let discount_in = headers.named("Discount in € / %")?;
    let columns: Vec<(u32, u32)> = (1..)
        .map_while(|level| {
            let from = headers.find(&format!("Growth level {level}"))?;
            Some((from, headers.find(&format!("Discount level {level}"))?))
        })
        .collect();
    if columns.is_empty() {
        return Err(CoreError::NoColumn("Growth level 1".to_owned()));
    }
    let rows = (head + 1..=grid.size().0).filter_map(|row| {
        let text = |column| text(grid, row, column);
        if !is_condition(&text(id), &text(supplier)) {
            return None;
        }
        let interpolated = text(interpolation) == "yes";
        let levels = levels(grid, row, &columns);
        Some(ContractRow {
            row,
            id: text(id),
            supplier: text(supplier),
            description: text(description),
            identifier: text(identifier),
            counts: is_active(&text(agreement), &text(excluded)),
            offer: levels.and_then(|levels| {
                offer(
                    levels,
                    unit(&text(levels_in))?,
                    unit(&text(discount_in))?,
                    interpolated,
                )
            }),
            currency: text(currency),
            invoicing: Invoicing::read(&text(invoicing), None),
            kind: match text(kind).as_str() {
                "Service" => Some(OutputKind::Service),
                "Purchase Price Reduction" => Some(OutputKind::PriceReduction),
                _ => None,
            },
            interpolated,
            validity: text(validity),
        })
    });
    Ok(ContractBook {
        rows: rows.collect(),
    })
}

fn unit(text: &str) -> Option<Unit> {
    match text {
        "in €" => Some(Unit::Amount),
        "in %" => Some(Unit::Percent),
        _ => None,
    }
}

/// The levels up to the first empty one; `None` if one is no number.
fn levels(grid: &impl Grid, row: u32, columns: &[(u32, u32)]) -> Option<Vec<Level>> {
    let mut levels = Vec::with_capacity(columns.len());
    for (from, discount) in columns {
        let read = |column| {
            let value = grid.content(row, column).value;
            match value {
                Value::Empty => Some(None),
                Value::Text(text) if text.trim().is_empty() => Some(None),
                other => number(&other).map(|found| Some(found.round_dp(DIGITS).normalize())),
            }
        };
        let Some(from) = read(*from)? else {
            break;
        };
        let discount = read(*discount)?.unwrap_or_default();
        levels.push(Level { from, discount });
    }
    Some(levels)
}

fn offer(
    mut levels: Vec<Level>,
    levels_in: Unit,
    discount_in: Unit,
    interpolated: bool,
) -> Option<Offer> {
    if let [Level { from, discount }] = levels.as_slice()
        && *from <= Decimal::ZERO
    {
        return Some(match discount_in {
            Unit::Percent => Offer::Share(*discount),
            Unit::Amount => Offer::Amount(*discount),
        });
    }
    if levels.is_empty() || discount_in == Unit::Amount {
        return None;
    }
    // A start with nothing matters only if the share rises from there.
    if !interpolated {
        let nothing = levels.iter().take_while(|level| level.discount.is_zero());
        let nothing = nothing.count();
        levels.drain(..nothing);
    }
    Some(Offer::Levels { levels_in, levels })
}

/// The supplier with the contract's name, if only one fits.
pub fn suggest_contract_supplier<'a>(
    contract: &Contract,
    book: &'a ContractBook,
) -> Option<&'a str> {
    let named = contract.supplier.as_deref()?;
    let suppliers = book.suppliers();
    let like = |wanted: NameMatch| -> Vec<&'a str> {
        let found = suppliers.iter().copied();
        found
            .filter(|name| compare_names(name, named) == wanted)
            .collect()
    };
    let equal = like(NameMatch::Equal);
    let found = if equal.is_empty() {
        like(NameMatch::Similar)
    } else {
        equal
    };
    match found.as_slice() {
        [only] => Some(only),
        _ => None,
    }
}
