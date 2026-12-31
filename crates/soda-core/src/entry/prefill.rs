//! Fills in what the contract and the supplier's rows say.

use std::collections::BTreeSet;

use super::{EntryBook, EntryDraft, EntryField, EntryRow, day_text};
use crate::{
    calculate::Invoicing,
    calendar::{date, day},
    contract::{Contract, ContractTerm, Once, mentions, plain, same_name},
    output::OutputKind,
};

/// The only item, if all are the same.
fn only<T: Ord>(items: impl IntoIterator<Item = T>) -> Option<T> {
    let mut items: BTreeSet<T> = items.into_iter().collect();
    let first = items.pop_first()?;
    items.is_empty().then_some(first)
}

fn is_autoship(text: &str) -> bool {
    text.to_lowercase().contains("autoship")
}

/// What a contract says about a condition, in the workbook's words.
pub(super) fn term_values(contract: &Contract, term: &ContractTerm) -> Vec<(EntryField, String)> {
    let yes_or_no = |yes| if yes { "yes" } else { "no" }.to_owned();
    let year = |day: Option<u32>| day.and_then(date).map(|(year, ..)| year);
    let mut values = vec![
        (EntryField::Grants, term.offer.to_string()),
        (EntryField::Interpolated, yes_or_no(term.interpolated)),
    ];
    // A share alone says nothing about it.
    if !term.currency.is_empty() {
        values.push((EntryField::Currency, term.currency.clone()));
    }
    if let Some(invoicing) = term.invoicing {
        let word = match invoicing {
            Invoicing::Quarterly => "quarterly",
            Invoicing::BiAnnually => "bi-annually",
            Invoicing::Annually => "annually",
            Invoicing::OneOff(_) => "one-off",
        };
        values.push((EntryField::Invoicing, word.to_owned()));
    }
    if let Some(due) = term.once.as_ref().and_then(|own| own.due) {
        values.push((EntryField::Due, day_text(due)));
    }
    if let Some(kind) = term.kind {
        let word = match kind {
            OutputKind::PriceReduction => "Purchase Price Reduction",
            OutputKind::Service => "Service",
        };
        values.push((EntryField::Kind, word.to_owned()));
    }
    // A period of its own says something else than the contract.
    if let Some(until) = year(contract.until).filter(|_| !term.own_period) {
        let validity = if contract.extended {
            "permanent".to_owned()
        } else {
            format!("only {until}")
        };
        values.push((EntryField::Validity, validity));
    }
    if let Some(from) = year(contract.from) {
        values.push((EntryField::ContractYear, from.to_string()));
    }
    values
}

impl EntryBook {
    /// A draft with what is the same for every condition of a supplier, or
    /// what is known about one without conditions.
    pub fn empty_draft(&self, supplier: &str) -> EntryDraft {
        let mut draft = EntryDraft::default();
        for (field, text) in [
            (EntryField::Interpolated, "no"),
            (EntryField::Incremental, "no"),
            (EntryField::Signed, "yes"),
        ] {
            draft.set(field, text);
        }
        if supplier.is_empty() {
            return draft;
        }
        draft.set(EntryField::Supplier, supplier);
        let fields = [
            EntryField::Organisation,
            EntryField::Contractor,
            EntryField::SapNumber,
            EntryField::Currency,
        ];
        let has_rows = self.rows_of(supplier).next().is_some();
        for field in fields {
            let own = if has_rows {
                only(self.rows_of(supplier).map(|row| row.get(field)))
            } else {
                only(self.known.values(supplier, field))
            };
            if let Some(own) = own.filter(|own| !own.is_empty()) {
                draft.set(field, own);
            }
        }
        draft
    }

    /// A draft for a contract's condition.
    pub fn prefill(&self, contract: &Contract, term: &ContractTerm, supplier: &str) -> EntryDraft {
        let mut draft = self.empty_draft(supplier);
        for (field, text) in term_values(contract, term) {
            draft.set(field, &text);
        }
        let name = match &term.range {
            Some(range) => format!("{} - {range}", term.name),
            None => term.name.clone(),
        };
        draft.set(EntryField::Description, &name);
        // Only the conditions of an annex have none.
        let annex = contract.supplement.as_ref().filter(|_| term.once.is_none());
        if let Some(number) = annex.and_then(|own| own.number.as_deref()) {
            draft.set(EntryField::Comment, number);
        }
        if let Some(once) = &term.once {
            for (field, day) in [
                (EntryField::From, once.from),
                (EntryField::Until, once.until),
            ] {
                if let Some(day) = day {
                    draft.set(field, &day_text(day));
                }
            }
        } else if !matches!(term.invoicing, Some(Invoicing::OneOff(_))) && !term.own_period {
            let (first, last) = self.period(contract);
            draft.set(EntryField::From, &first);
            draft.set(EntryField::Until, &last);
        }
        if let Some((source, identifier)) = self.suggest_match(term, supplier) {
            draft.set(EntryField::Source, source);
            draft.set(EntryField::Identifier, identifier);
        }
        draft
    }

    /// Adds the quarter or half-year to the name of a condition of a
    /// supplementary agreement if another one of the contract, a row of its
    /// supplier or one of the `others` has the same name.
    pub fn name_apart<'a>(
        &self,
        draft: &mut EntryDraft,
        contract: &Contract,
        term: &ContractTerm,
        others: impl IntoIterator<Item = &'a str>,
    ) {
        let (Some(label), Some(name)) = (
            term.once.as_ref().and_then(Once::label),
            draft.get(EntryField::Description),
        ) else {
            return;
        };
        let own = plain(name);
        let mut words = own.split(|c: char| !c.is_alphanumeric());
        if words.any(|word| ["q1", "q2", "q3", "q4", "h1", "h2"].contains(&word)) {
            return;
        }
        let is_same = |other: &str| {
            let other = plain(other);
            let rest = other.strip_prefix(&own);
            let ends = ["", " - q1", " - q2", " - q3", " - q4", " - h1", " - h2"];
            rest.is_some_and(|rest| ends.contains(&rest))
        };
        let supplier = draft.get(EntryField::Supplier).unwrap_or_default();
        let rows = self.rows_of(supplier);
        let mut names = rows.map(|row| row.get(EntryField::Description));
        let titles = contract.terms.iter().filter(|own| own.name == term.name);
        let is_used = titles.count() > 1 || names.any(is_same) || others.into_iter().any(is_same);
        drop(names);
        if is_used {
            let name = format!("{name} - {label}");
            draft.set(EntryField::Description, &name);
        }
    }

    /// The part of the workbook's year in which a contract is valid.
    pub(super) fn period(&self, contract: &Contract) -> (String, String) {
        let (first, last) = (day(self.year, 1, 1), day(self.year, 12, 31));
        let within = |day: &u32| first <= Some(*day) && Some(*day) <= last;
        let from = contract.from.filter(within).or(first);
        let until = contract.until.filter(|_| !contract.extended);
        let until = until.filter(within).or(last);
        let text = |day: Option<u32>| day.map_or_else(String::new, day_text);
        (text(from), text(until))
    }

    /// How the supplier's similar rows are matched with the manual figures,
    /// if that is the same for all of them.
    fn suggest_match(&self, term: &ContractTerm, supplier: &str) -> Option<(&str, &str)> {
        let identifier = |row: &EntryRow| row.get(EntryField::Identifier).to_owned();
        let has_autoship = |row: &EntryRow| {
            is_autoship(row.get(EntryField::Description)) || is_autoship(&identifier(row))
        };
        let wants_autoship = is_autoship(&term.name);
        let similar = |row: &&EntryRow| {
            if has_autoship(row) != wants_autoship {
                return false;
            }
            let own = |range: &str| {
                let words = format!("{} {}", row.get(EntryField::Description), identifier(row));
                mentions(&words, range)
            };
            term.range.as_deref().is_none_or(own)
        };
        let of = |row: &EntryRow| -> (String, String) {
            (row.get(EntryField::Source).to_owned(), identifier(row))
        };
        let rows: Vec<&EntryRow> = self.rows_of(supplier).filter(similar).collect();
        let named = rows
            .iter()
            .filter(|row| same_name(&term.name, row.get(EntryField::Description)));
        let found = only(named.map(|row| of(row)))
            .or_else(|| only(rows.iter().map(|row| of(row))))
            .or_else(|| {
                // Rows for some products only say nothing about the others.
                let whole = rows.iter().filter(|_| term.range.is_none());
                let whole = whole.filter(|row| identifier(row).contains("Total"));
                only(whole.map(|row| of(row)))
            })?;
        let row = rows.into_iter().find(|row| of(row) == found)?;
        Some((row.get(EntryField::Source), row.get(EntryField::Identifier)))
    }
}
