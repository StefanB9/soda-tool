//! Reads the conditions line by line.

use rust_decimal::Decimal;

use super::{
    super::{
        ContractCell, ContractLine, ContractTerm, Offer,
        values::{self, Bound},
    },
    Columns, EXPECTED, Notes, starts, text,
};
use crate::calculate::{Invoicing, Level, Unit};

/// A condition while its lines are read.
struct Row {
    name: String,
    notes: Vec<u8>,
    invoicing: Option<Invoicing>,
    words: Vec<String>,
    /// The offer of each column.
    offers: Vec<Option<Offer>>,
}

/// Reads the conditions line by line.
pub(super) struct Rows<'a> {
    columns: &'a Columns,
    notes: &'a Notes,
    found: Vec<Row>,
    /// Lines that belong to no condition don't belong to the last one either.
    open: bool,
    to_read: Vec<String>,
}

impl<'a> Rows<'a> {
    pub(super) fn new(columns: &'a Columns, notes: &'a Notes) -> Self {
        Self {
            columns,
            notes,
            found: Vec::new(),
            open: false,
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
            self.open = false;
            return;
        }
        let whole = text(line);
        let invoicing = before.iter().find_map(|cell| values::invoicing(&cell.text));
        let (name, notes) =
            label.map_or_else(Default::default, |cell| values::footnotes(&cell.text));
        if let Some(bound) = bound {
            let levels = self.found.last().is_some_and(|row| {
                let mut offers = row.offers.iter().flatten();
                offers.any(|offer| matches!(offer, Offer::Levels { .. }))
            });
            if bound == Bound::Below || !self.open || !levels {
                self.start(name, notes);
            }
            self.level(bound, &values);
        } else if !values.is_empty() {
            let mut figures = Vec::with_capacity(values.len());
            for (column, cell) in &values {
                let share = values::share(&cell.text).map(Offer::Share);
                let offer = share.or_else(|| values::amount(&cell.text).map(Offer::Amount));
                figures.extend(offer.map(|offer| (*column, offer)));
            }
            if name.is_empty() {
                // Such as "paid on Net I" above the values.
                return;
            }
            if figures.len() < values.len() {
                self.open = false;
                self.to_read.push(whole);
                return;
            }
            self.start(name, notes);
            // One amount in the middle is for all columns.
            if let [(_, offer @ Offer::Amount(_))] = figures.as_slice() {
                let offers = self.found.last_mut().map(|row| &mut row.offers);
                for own in offers.into_iter().flatten() {
                    *own = Some(offer.clone());
                }
            } else {
                for (column, offer) in figures {
                    self.set(column, offer);
                }
            }
        }
        if let Some(row) = self.found.last_mut().filter(|_| self.open) {
            row.invoicing = row.invoicing.or(invoicing);
            row.words.push(whole);
        }
    }

    fn start(&mut self, name: String, notes: Vec<u8>) {
        self.open = true;
        self.found.push(Row {
            name,
            notes,
            invoicing: None,
            words: Vec::new(),
            offers: self.columns.all.iter().map(|_| None).collect(),
        });
    }

    fn set(&mut self, column: usize, offer: Offer) {
        let row = self.found.last_mut();
        if let Some(own) = row.and_then(|row| row.offers.get_mut(column)) {
            *own = Some(offer);
        }
    }

    fn level(&mut self, bound: Bound, values: &[(usize, &ContractCell)]) {
        for (column, cell) in values {
            let Some(discount) = values::share(&cell.text) else {
                self.to_read.push(cell.text.clone());
                continue;
            };
            let row = self.found.last_mut();
            let Some(own) = row.and_then(|row| row.offers.get_mut(*column)) else {
                continue;
            };
            let (from, unit) = match bound {
                Bound::Below => (Decimal::ZERO, None),
                Bound::From(from, unit) => (from, Some(unit)),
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

    pub(super) fn finish(self) -> (Vec<ContractTerm>, Vec<String>) {
        let mut terms = Vec::new();
        for mut row in self.found {
            for offer in &mut row.offers {
                *offer = offer.take().and_then(granted);
            }
            let whole = self
                .columns
                .all
                .iter()
                .position(|column| column.range.is_none());
            let for_all = whole.and_then(|whole| row.offers.get(whole).cloned().flatten());
            let same = row
                .offers
                .iter()
                .all(|offer| offer == row.offers.first().unwrap_or(&None));
            for (column, offer) in self.columns.all.iter().zip(&row.offers) {
                let Some(offer) = offer else {
                    continue;
                };
                let is_first = terms
                    .last()
                    .is_none_or(|term: &ContractTerm| term.words != row.words);
                let repeats = if same {
                    !is_first
                } else {
                    column.range.is_some() && for_all.as_ref() == Some(offer)
                };
                if repeats {
                    continue;
                }
                terms.push(ContractTerm {
                    name: row.name.clone(),
                    range: column.range.clone().filter(|_| !same),
                    offer: offer.clone(),
                    currency: column.currency.clone(),
                    invoicing: row.invoicing,
                    kind: self.notes.kind(&row.notes),
                    interpolated: self.notes.says(&row.notes, &["interpolation"]),
                    own_period: self
                        .notes
                        .says(&row.notes, &["deviating term", "abweichende laufzeit"]),
                    words: row.words.clone(),
                });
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
