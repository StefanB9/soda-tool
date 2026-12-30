//! Compares a contract's conditions with the workbook's rows.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Display, Formatter},
};

use rust_decimal::Decimal;

use super::{Contract, ContractBook, ContractRow, ContractTerm, Offer, matching};
use crate::{
    amount::amount_text,
    calculate::{Invoicing, Unit},
    calendar::{date, day_text},
    output::OutputKind,
};

/// The rows the user chose, by the key of the contract's condition: each by
/// its number, or by what it is for.
pub type ContractChoices = BTreeMap<String, BTreeSet<String>>;

/// What is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aspect {
    /// The discount or amount.
    Discount,
    /// The levels with their discounts.
    Levels,
    /// The share rises evenly between two levels.
    Interpolation,
    /// The currency.
    Currency,
    /// When it is invoiced.
    Invoicing,
    /// The day of a one-off.
    Due,
    /// Price reduction or service.
    Kind,
    /// Whether it goes on after the contract's last day.
    Extension,
    /// Whether the row counts towards the results.
    Counts,
}

/// Something the workbook says differently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractDifference {
    /// What is different.
    pub aspect: Aspect,
    /// What the contract says.
    pub contract: String,
    /// What the workbook says.
    pub workbook: String,
    /// Its lasting identity; it changes with the values.
    pub key: String,
}

/// A row that belongs to a condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedRow {
    /// Its position in the [`ContractBook`].
    pub row: usize,
    /// What it says differently.
    pub differences: Vec<ContractDifference>,
    /// What one of both does not state clearly, so it was not compared.
    pub unclear: Vec<Aspect>,
}

/// The rows of a condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Matching {
    /// They belong to it.
    Rows(Vec<MatchedRow>),
    /// They may belong to it; the user chooses.
    Choose(Vec<usize>),
    /// There is no such row.
    None,
}

/// A condition of the contract next to the workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractCondition {
    /// The contract's condition.
    pub term: ContractTerm,
    /// Its lasting identity, the same in a renewed contract.
    pub key: String,
    /// Its rows.
    pub matching: Matching,
}

impl ContractCondition {
    /// The lasting identity of the finding that it has no row; it changes with
    /// what is granted.
    pub fn missing_key(&self) -> String {
        let offer = &self.term.offer;
        format!("missing|{}|{offer}", self.key)
    }
}

/// A contract next to the workbook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractCheck {
    /// The contract's conditions, from top to bottom.
    pub conditions: Vec<ContractCondition>,
    /// The supplier's other rows that count, as positions in the
    /// [`ContractBook`]. They may come from another contract.
    pub unmentioned: Vec<usize>,
}

/// Compares a contract with a supplier's rows.
pub fn compare_contract(
    contract: &Contract,
    supplier: &str,
    book: &ContractBook,
    choices: &ContractChoices,
) -> ContractCheck {
    let rows: Vec<(usize, &ContractRow)> = book
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.supplier == supplier)
        .collect();
    let keys = keys(contract, supplier);
    let chosen: Vec<Vec<usize>> = keys
        .iter()
        .map(|key| {
            let chosen = choices.get(key);
            let is_chosen =
                |row: &ContractRow| chosen.is_some_and(|chosen| chosen.contains(&row.member()));
            let own = rows.iter().filter(|(_, row)| is_chosen(row));
            own.map(|(index, _)| *index).collect()
        })
        .collect();
    let found = matching::find(contract, &rows, &chosen);
    let named: BTreeSet<usize> = found
        .iter()
        .flat_map(|found| found.rows.iter().chain(&found.possible))
        .copied()
        .collect();
    let unmentioned = rows
        .iter()
        // An agreement only adds to the contract that has the others.
        .filter(|_| contract.supplement.is_none())
        .filter(|(index, row)| row.counts && !named.contains(index))
        .map(|(index, _)| *index)
        .collect();
    let conditions = contract
        .terms
        .iter()
        .zip(keys)
        .zip(found)
        .map(|((term, key), found)| {
            let matched: Vec<MatchedRow> = found
                .rows
                .iter()
                .filter_map(|index| {
                    Some(compare_row(contract, term, *index, book.rows.get(*index)?))
                })
                .collect();
            let matching = if !matched.is_empty() {
                Matching::Rows(matched)
            } else if found.possible.is_empty() {
                Matching::None
            } else {
                Matching::Choose(found.possible)
            };
            ContractCondition {
                term: term.clone(),
                key,
                matching,
            }
        })
        .collect();
    ContractCheck {
        conditions,
        unmentioned,
    }
}

/// The key of each condition; a second one with the same name gets a number,
/// and those of a file's second table are not the first one's.
fn keys(contract: &Contract, supplier: &str) -> Vec<String> {
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    let table = if contract.part > 1 {
        format!("|part {}", contract.part)
    } else {
        String::new()
    };
    let part = |term: &ContractTerm| match &contract.supplement {
        // Several can have the same title.
        Some(own) => {
            let number = own.number.as_deref().unwrap_or_default();
            let date = term.once.as_ref().map(|own| own.date.as_str());
            format!("|agreement {number}|{}{table}", date.unwrap_or_default())
        }
        None => table.clone(),
    };
    let terms = contract.terms.iter();
    terms
        .map(|term| {
            let range = term.range.as_deref().unwrap_or_default();
            let key = format!("{supplier}|{}|{range}{}", term.name, part(term)).to_lowercase();
            let count = seen.entry(key.clone()).or_default();
            *count += 1;
            if *count == 1 {
                key
            } else {
                format!("{key}|{count}")
            }
        })
        .collect()
}

fn compare_row(
    contract: &Contract,
    term: &ContractTerm,
    index: usize,
    row: &ContractRow,
) -> MatchedRow {
    let has_levels = |offer: Option<&Offer>| matches!(offer, Some(Offer::Levels { .. }));
    let term_levels = has_levels(Some(&term.offer));
    let offer = if term_levels || has_levels(row.offer.as_ref()) {
        Aspect::Levels
    } else {
        Aspect::Discount
    };
    let known = |text: &String| !text.is_empty();
    let mut both = vec![
        (
            offer,
            Some(term.offer.to_string()),
            row.offer.as_ref().map(ToString::to_string),
        ),
        (
            Aspect::Currency,
            Some(term.currency.clone()).filter(known),
            Some(row.currency.clone()).filter(known),
        ),
        (
            Aspect::Invoicing,
            term.invoicing.map(invoicing_text),
            row.invoicing.map(invoicing_text),
        ),
        (
            Aspect::Kind,
            term.kind.map(kind_text),
            row.kind.map(kind_text),
        ),
        (
            Aspect::Counts,
            Some("agreed".to_owned()),
            Some(
                if row.counts {
                    "agreed"
                } else {
                    "does not count"
                }
                .to_owned(),
            ),
        ),
    ];
    if term_levels {
        let answer = |yes: bool| Some(if yes { "yes" } else { "no" }.to_owned());
        let own = (
            Aspect::Interpolation,
            answer(term.interpolated),
            answer(row.interpolated),
        );
        both.push(own);
    }
    if let Some(own) = &term.once {
        both.push((Aspect::Due, own.due.map(day_text), row.due.map(day_text)));
    }
    // What happens once or has a period of its own is not extended.
    if !term.own_period && !matches!(term.invoicing, Some(Invoicing::OneOff(_))) {
        let own = extension(contract, row);
        both.push((Aspect::Extension, own.0, own.1));
    }
    let member = row.member();
    let mut differences = Vec::new();
    let mut unclear = Vec::new();
    for (aspect, contract, workbook) in both {
        match (contract, workbook) {
            (Some(contract), Some(workbook)) if contract == workbook => {}
            (Some(contract), Some(workbook)) => differences.push(ContractDifference {
                aspect,
                key: format!("{aspect:?}|{member}|{contract}|{workbook}"),
                contract,
                workbook,
            }),
            _ => unclear.push(aspect),
        }
    }
    differences.sort_by_key(|difference| difference.aspect);
    unclear.sort_unstable();
    MatchedRow {
        row: index,
        differences,
        unclear,
    }
}

/// How long both go on.
fn extension(contract: &Contract, row: &ContractRow) -> (Option<String>, Option<String>) {
    let last = contract.until.and_then(date).map(|(year, ..)| year);
    let own = last.map(|year| {
        if contract.extended {
            "extended every year".to_owned()
        } else {
            format!("only {year}")
        }
    });
    let workbook = match row.validity.as_str() {
        "" => None,
        // Both are the same thing.
        "permanent" if contract.extended => own.clone(),
        other => Some(other.to_owned()),
    };
    (own, workbook)
}

/// A share in percent, such as "3.1%".
fn share(share: Decimal) -> String {
    format!("{}%", (share * Decimal::ONE_HUNDRED).normalize())
}

impl Display for Offer {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Share(value) => f.write_str(&share(*value)),
            Self::Amount(amount) => f.write_str(&amount_text(*amount)),
            Self::Levels {
                levels_in,
                discount_in,
                levels,
            } => {
                let text = |unit: &Unit, value| match unit {
                    Unit::Percent => share(value),
                    Unit::Amount => amount_text(value),
                };
                for (index, level) in levels.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    let from = text(levels_in, level.from);
                    write!(f, "from {from}: {}", text(discount_in, level.discount))?;
                }
                Ok(())
            }
        }
    }
}

fn invoicing_text(invoicing: Invoicing) -> String {
    match invoicing {
        Invoicing::Quarterly => "quarterly",
        Invoicing::BiAnnually => "bi-annually",
        Invoicing::Annually => "annually",
        Invoicing::OneOff(_) => "one-off",
    }
    .to_owned()
}

fn kind_text(kind: OutputKind) -> String {
    match kind {
        OutputKind::PriceReduction => "price reduction",
        OutputKind::Service => "service",
    }
    .to_owned()
}
