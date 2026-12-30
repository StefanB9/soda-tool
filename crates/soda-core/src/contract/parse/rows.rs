//! Reads the conditions line by line.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;

use super::{
    super::{
        ContractCell, ContractLine, ContractTerm, Offer, TermColumns,
        columns::split,
        values::{self, Bound},
    },
    Columns, EXPECTED, Notes, Place, starts, text,
};
use crate::calculate::{Invoicing, Level, Unit};

/// Lines that say how a condition is calculated. They are no names.
const ABOUT: [&str; 4] = ["calculated on", "berechn", "total ", "gesamt"];

/// A condition while its lines are read.
struct Row {
    name: String,
    notes: Vec<u8>,
    invoicing: Option<Invoicing>,
    words: Vec<String>,
    /// The offer of each column.
    offers: Vec<Option<Offer>>,
    /// The columns of a value are not clear.
    unsure: bool,
}

/// What the lines below the last name belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// To the last condition.
    Condition,
    /// To a forecast.
    Forecast,
    /// To nothing.
    Nothing,
}

/// Reads the conditions line by line.
pub(super) struct Rows<'a> {
    columns: &'a Columns,
    notes: &'a Notes,
    found: Vec<Row>,
    part: Part,
    to_read: Vec<String>,
}

/// True if a line goes on with what stands above it.
fn goes_on(name: &str) -> bool {
    let text = name.to_lowercase();
    name.is_empty()
        || values::invoicing(name).is_some()
        || ABOUT.iter().any(|word| text.starts_with(word))
}

impl<'a> Rows<'a> {
    pub(super) fn new(columns: &'a Columns, notes: &'a Notes) -> Self {
        Self {
            columns,
            notes,
            found: Vec::new(),
            part: Part::Nothing,
            to_read: Vec::new(),
        }
    }

    pub(super) fn add(&mut self, line: &ContractLine) {
        let values: Vec<(usize, &ContractCell)> = line
            .cells
            .iter()
            .filter_map(|cell| Some((self.columns.of(cell)?, cell)))
            .collect();
        let before = line.cells.len() - values.len();
        let before = line.cells.get(..before).unwrap_or_default();
        let bound = before.iter().find_map(|cell| values::bound(&cell.text));
        let label = before
            .first()
            .filter(|cell| values::bound(&cell.text).is_none());
        if starts(line, &EXPECTED) {
            self.part = Part::Forecast;
            return;
        }
        let whole = text(line);
        let invoicing = before.iter().find_map(|cell| values::invoicing(&cell.text));
        let (name, notes) =
            label.map_or_else(Default::default, |cell| values::footnotes(&cell.text));
        let has_name = !name.is_empty() && (bound.is_none() || !goes_on(&name));
        if self.part == Part::Forecast && !has_name {
            return;
        }
        if let Some(bound) = bound {
            self.start_levels(bound, name, notes, &values);
            self.level(bound, &values);
        } else if !values.is_empty() {
            if name.is_empty() {
                // Such as "paid on Net I" above the values.
                return;
            }
            if !self.values(name, notes, &values) {
                self.part = Part::Nothing;
                self.to_read.push(whole);
                return;
            }
        }
        let is_open = self.part == Part::Condition;
        if let Some(row) = self.found.last_mut().filter(|_| is_open) {
            row.invoicing = row.invoicing.or(invoicing);
            row.words.push(whole);
        }
    }

    /// Reads a line of shares and amounts; false if there is something else.
    fn values(&mut self, name: String, notes: Vec<u8>, values: &[(usize, &ContractCell)]) -> bool {
        let mut figures = Vec::with_capacity(values.len());
        for (column, cell) in values {
            let share = values::share(&cell.text).map(Offer::Share);
            let offer = share.or_else(|| values::amount(&cell.text).map(Offer::Amount));
            figures.extend(offer.map(|offer| (*column, offer)));
        }
        if figures.len() < values.len() {
            return false;
        }
        self.start(name, notes);
        let places = self.places(values);
        if let Some(row) = self.found.last_mut() {
            // A value that is printed once can be for several columns.
            let offers = figures.into_iter().map(|(_, offer)| offer);
            for (places, offer) in places.into_iter().zip(offers) {
                for place in places {
                    if let Some(own) = row.offers.get_mut(place) {
                        *own = Some(offer.clone());
                    }
                }
            }
        }
        true
    }

    /// The columns of each value of a line.
    fn places(&mut self, values: &[(usize, &ContractCell)]) -> Vec<Vec<usize>> {
        let [(column, cell)] = values else {
            return values.iter().map(|(column, _)| vec![*column]).collect();
        };
        match self.columns.place(cell, *column) {
            Place::One(column) => vec![vec![column]],
            Place::All { unsure } => {
                if let Some(row) = self.found.last_mut() {
                    row.unsure |= unsure;
                }
                vec![(0..self.columns.all.len()).collect()]
            }
        }
    }

    fn start(&mut self, name: String, notes: Vec<u8>) {
        self.part = Part::Condition;
        self.found.push(Row {
            name,
            notes,
            invoicing: None,
            words: Vec::new(),
            offers: self.columns.all.iter().map(|_| None).collect(),
            unsure: false,
        });
    }

    /// Starts a condition if a line with a level does not belong to the last
    /// one.
    fn start_levels(
        &mut self,
        bound: Bound,
        name: String,
        notes: Vec<u8>,
        values: &[(usize, &ContractCell)],
    ) {
        let is_open = self.part == Part::Condition;
        let last = self.found.last().filter(|row| {
            let mut offers = row.offers.iter().flatten();
            is_open && offers.any(|offer| matches!(offer, Offer::Levels { .. }))
        });
        let Some(last) = last else {
            self.start(name, notes);
            return;
        };
        if bound != Bound::Below {
            return;
        }
        if !goes_on(&name) {
            self.start(name, notes);
            return;
        }
        let has_levels = |column: &usize| {
            let offer = last.offers.get(*column).and_then(Option::as_ref);
            matches!(offer, Some(Offer::Levels { levels, .. }) if !levels.is_empty())
        };
        if values.iter().any(|(column, _)| has_levels(column)) {
            // Another one with the same name.
            let (name, notes) = (last.name.clone(), last.notes.clone());
            self.start(name, notes);
        }
    }

    fn level(&mut self, bound: Bound, values: &[(usize, &ContractCell)]) {
        let places = self.places(values);
        for (places, (_, cell)) in places.into_iter().zip(values) {
            let Some(discount) = values::share(&cell.text) else {
                self.to_read.push(cell.text.clone());
                continue;
            };
            let (from, unit) = match bound {
                Bound::Below => (Decimal::ZERO, None),
                Bound::From(from, unit) => (from, Some(unit)),
            };
            for place in places {
                let row = self.found.last_mut();
                let Some(own) = row.and_then(|row| row.offers.get_mut(place)) else {
                    continue;
                };
                let offer = own.get_or_insert(Offer::Levels {
                    levels_in: Unit::Percent,
                    levels: Vec::new(),
                });
                if let Offer::Levels { levels_in, levels } = offer {
                    *levels_in = unit.unwrap_or(*levels_in);
                    // Nothing below the first level is no level.
                    if unit.is_some() || !discount.is_zero() {
                        levels.push(Level { from, discount });
                    }
                }
            }
        }
    }

    pub(super) fn finish(self) -> (Vec<ContractTerm>, Vec<String>) {
        let mut terms = Vec::new();
        let mut seen: BTreeMap<String, u32> = BTreeMap::new();
        for row in self.found {
            // Columns with the same offer have it in common.
            let mut offers: Vec<(Offer, BTreeSet<String>)> = Vec::new();
            for (column, offer) in self.columns.all.iter().zip(row.offers) {
                let Some(offer) = offer.and_then(granted) else {
                    continue;
                };
                let label = column.label.clone();
                match offers.iter_mut().find(|(own, _)| *own == offer) {
                    Some((_, labels)) => _ = labels.insert(label),
                    None => offers.push((offer, BTreeSet::from([label]))),
                }
            }
            for (offer, labels) in offers {
                let key = format!("{}|{offer}", row.name).to_lowercase();
                let count = seen.entry(key.clone()).or_default();
                *count += 1;
                let term = ContractTerm {
                    name: row.name.clone(),
                    range: None,
                    offer,
                    currency: String::new(),
                    invoicing: row.invoicing,
                    kind: self.notes.kind(&row.notes),
                    interpolated: self.notes.says(&row.notes, &["interpolation"]),
                    own_period: self
                        .notes
                        .says(&row.notes, &["deviating term", "abweichende laufzeit"]),
                    words: row.words.clone(),
                    columns: TermColumns {
                        key: format!("{key}|{count}"),
                        labels,
                        unsure: row.unsure,
                    },
                };
                terms.append(&mut split(&term, &self.columns.all));
            }
        }
        (terms, self.to_read)
    }
}

/// An offer without the levels that give nothing any more; `None` if nothing
/// is left.
fn granted(offer: Offer) -> Option<Offer> {
    match offer {
        Offer::Share(value) | Offer::Amount(value) => (!value.is_zero()).then_some(offer),
        Offer::Levels {
            levels_in,
            mut levels,
        } => {
            while levels.last().is_some_and(|level| level.discount.is_zero()) {
                levels.pop();
            }
            (!levels.is_empty()).then_some(Offer::Levels { levels_in, levels })
        }
    }
}
