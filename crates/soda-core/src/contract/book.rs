//! The workbook's conditions as a contract would state them.

use std::collections::BTreeSet;

use rust_decimal::Decimal;

use super::{Contract, Offer, values::day_of};
use crate::{
    calculate::{Invoicing, Level, Unit},
    check::{head_row, is_active, is_condition, number},
    error::CoreError,
    headers::Headers,
    known::KnownSuppliers,
    layout::{Grid, Value, text},
    output::OutputKind,
    suggest::{NameMatch, compare_names, letters},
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
    /// The day of a one-off, counted from 1970-01-01.
    pub due: Option<u32>,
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
    /// The suppliers without conditions in order.
    others: Vec<String>,
}

impl ContractBook {
    /// The names of the suppliers in order.
    pub fn suppliers(&self) -> Vec<&str> {
        let names: BTreeSet<&str> = self.rows.iter().map(|row| row.supplier.as_str()).collect();
        names.into_iter().collect()
    }

    /// Adds the suppliers that have no conditions.
    #[must_use]
    pub fn with_suppliers(mut self, known: &KnownSuppliers) -> Self {
        let own: BTreeSet<String> = self.suppliers().into_iter().map(letters).collect();
        let others = known.names().filter(|name| !own.contains(&letters(name)));
        self.others = others.map(str::to_owned).collect();
        self.others.sort_unstable();
        self
    }

    /// The names of the suppliers without conditions in order.
    pub fn others(&self) -> &[String] {
        &self.others
    }

    /// Every supplier's name.
    fn names(&self) -> impl Iterator<Item = &str> {
        let others = self.others.iter().map(String::as_str);
        self.suppliers().into_iter().chain(others)
    }

    /// How the workbook writes a name, if it has it.
    pub fn supplier_spelled(&self, name: &str) -> Option<&str> {
        self.names()
            .find(|own| compare_names(own, name) == NameMatch::Equal)
    }

    /// The suppliers with similar names.
    pub fn suppliers_like(&self, name: &str) -> Vec<&str> {
        self.names()
            .filter(|own| compare_names(own, name) == NameMatch::Similar)
            .collect()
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
    // Only one-offs need it.
    let due = headers.find("Condition date (one-off)");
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
            due: due.and_then(|column| day_of(&text(column))),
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
        others: Vec::new(),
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
    if levels.is_empty() {
        return None;
    }
    // A start with nothing matters only if the share rises from there.
    if !interpolated {
        let nothing = levels.iter().take_while(|level| level.discount.is_zero());
        let nothing = nothing.count();
        levels.drain(..nothing);
    }
    Some(Offer::Levels {
        levels_in,
        discount_in,
        levels,
    })
}

/// Shorter names are too often similar by chance.
const TELLING: usize = 7;

/// True if a contract's name starts with a supplier's, apart from one letter
/// that is missing, added or different.
fn is_almost(own: &str, named: &str) -> bool {
    let (own, named): (Vec<char>, Vec<char>) = (own.chars().collect(), named.chars().collect());
    let same = own.iter().zip(&named).take_while(|(a, b)| a == b).count();
    let starts = |named: Option<&[char]>, own: Option<&[char]>| matches!((named, own), (Some(named), Some(own)) if named.starts_with(own));
    own.len() >= TELLING
        && (starts(named.get(same + 1..), own.get(same + 1..))
            || starts(named.get(same + 1..), own.get(same..))
            || starts(named.get(same..), own.get(same + 1..)))
}

/// The supplier with the contract's name, if only one fits.
pub fn suggest_contract_supplier<'a>(
    contract: &Contract,
    book: &'a ContractBook,
) -> Option<&'a str> {
    let named = contract.supplier.as_deref()?;
    if let Some(same) = book.supplier_spelled(named) {
        return Some(same);
    }
    let only = |names: &[&'a str]| match names {
        [only] => Some(*only),
        _ => None,
    };
    // A contract often has the name and more, such as the legal form.
    let whole = letters(named);
    let similar = book.suppliers_like(named);
    let starts = similar.iter().copied().filter(|name| {
        let own = letters(name);
        own.starts_with(&whole) || whole.starts_with(&own)
    });
    let starts: Vec<&str> = starts.collect();
    if similar.is_empty() {
        let almost = book.names().filter(|own| is_almost(&letters(own), &whole));
        return only(&almost.collect::<Vec<_>>());
    }
    // Of several the user chooses: a wrong one is easily overlooked.
    only(if starts.is_empty() { &similar } else { &starts })
}
