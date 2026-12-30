//! Finds the workbook rows that belong to a contract's conditions.

use std::collections::BTreeSet;

use super::{Contract, ContractRow, ContractTerm, Offer};
use crate::calculate::{Invoicing, Unit};

/// Words that many names have; they don't tell conditions apart.
const COMMON: [&str; 17] = [
    "discount",
    "rabatt",
    "rebate",
    "agreement",
    "vereinbarung",
    "budget",
    "fee",
    "and",
    "und",
    "the",
    "of",
    "no",
    "nr",
    "eur",
    "gbp",
    "usd",
    "pln",
];
/// Starts of words that mean the same.
const SAME: [(&str, &str); 7] = [
    ("promo", "promotion"),
    ("aktion", "promotion"),
    ("autoship", "autoship"),
    ("werb", "marketing"),
    ("marketing", "marketing"),
    ("report", "report"),
    ("bericht", "report"),
];

/// How the names of a condition and a row relate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Name {
    Other,
    /// They share a word.
    Partly,
    /// One has all words of the other.
    Within,
    Same,
}

/// The words of a text, in small letters.
fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The words that tell a condition from others.
fn telling(name: &str) -> BTreeSet<String> {
    words(name)
        .into_iter()
        .filter(|word| !COMMON.contains(&word.as_str()))
        .map(|word| {
            let same = SAME.iter().find(|(start, _)| word.starts_with(start));
            same.map_or(word, |(_, meaning)| (*meaning).to_owned())
        })
        .collect()
}

fn compare(term: &str, row: &str) -> Name {
    let (term, row) = (telling(term), telling(row));
    if term.is_empty() || row.is_empty() || term.is_disjoint(&row) {
        Name::Other
    } else if term == row {
        Name::Same
    } else if term.is_subset(&row) || row.is_subset(&term) {
        Name::Within
    } else {
        Name::Partly
    }
}

/// A name without what does not matter.
pub(crate) fn plain(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// True if two names mean the same condition.
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim()) || compare(a, b) == Name::Same
}

/// True if a text mentions most of a product range.
pub(crate) fn mentions(text: &str, range: &str) -> bool {
    let (range, own) = (words(range), words(text));
    let common = range.intersection(&own).count();
    2 * common > range.len()
}

/// True if both grant the same, whatever the first level.
fn same_value(term: &Offer, row: Option<&Offer>) -> bool {
    let positive = |offer: &Offer| match offer {
        Offer::Levels { levels, .. } => {
            let levels = levels.iter().filter(|level| !level.discount.is_zero());
            Some(levels.copied().collect::<Vec<_>>())
        }
        _ => None,
    };
    // The contract's text says from when on the amount is granted.
    if let (
        Offer::Amount(amount),
        Some(Offer::Levels {
            discount_in,
            levels,
            ..
        }),
    ) = (term, row)
    {
        let only = matches!(levels.as_slice(), [level] if level.discount == *amount);
        return *discount_in == Unit::Amount && only;
    }
    row.is_some_and(|row| match (positive(term), positive(row)) {
        (Some(term), Some(row)) => term == row,
        _ => term == row,
    })
}

/// How well a row fits to a condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    /// Only one thing speaks for it.
    Possible,
    /// Several things speak for it; more is better.
    Likely(u8),
}

/// How well a row fits to a supplementary agreement. The name alone says
/// little, as another agreement can have the same with another date.
fn fit_agreement(term: &ContractTerm, due: Option<u32>, row: &ContractRow) -> Option<Fit> {
    if !matches!(row.invoicing, Some(Invoicing::OneOff(_))) {
        return None;
    }
    let is_named = compare(&term.name, &row.description) >= Name::Within;
    let value = same_value(&term.offer, row.offer.as_ref());
    match (due, row.due) {
        (Some(due), Some(own)) if due != own => None,
        (Some(_), Some(_)) if is_named && value => Some(Fit::Likely(u8::from(row.counts))),
        (Some(_), Some(_)) => (is_named || value).then_some(Fit::Possible),
        _ => is_named.then_some(Fit::Possible),
    }
}

fn fit(term: &ContractTerm, row: &ContractRow) -> Option<Fit> {
    let name = compare(&term.name, &row.description);
    let value = same_value(&term.offer, row.offer.as_ref());
    let range = term.range.as_deref();
    let range_named = range
        .is_some_and(|range| mentions(&format!("{} {}", row.description, row.identifier), range));
    let is_likely = match name {
        Name::Other => false,
        Name::Partly => value || range_named,
        // The number stays if the name does.
        Name::Same if plain(&term.name) == plain(&row.description) => true,
        // Without its range another row may be meant.
        Name::Within | Name::Same => value || range_named || range.is_none(),
    };
    if !is_likely {
        return (name >= Name::Within || value || range_named).then_some(Fit::Possible);
    }
    let name = match name {
        Name::Same => 2,
        Name::Within => 1,
        Name::Other | Name::Partly => 0,
    };
    let score = 8 * u8::from(value) + 4 * u8::from(range_named) + name;
    // Only tells rows apart that fit equally well.
    let own = telling(&row.identifier);
    let mut labels = term.columns.labels.iter();
    let shares_word = labels.any(|label| !telling(label).is_disjoint(&own));
    let score = 2 * score + u8::from(shares_word);
    Some(Fit::Likely(2 * score + u8::from(row.counts)))
}

/// The rows for a condition.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Found {
    /// Those that belong to it.
    pub(super) rows: Vec<usize>,
    /// If there are none: those that may belong to it.
    pub(super) possible: Vec<usize>,
}

/// Finds the rows of each condition. `chosen` has the rows the user chose,
/// `rows` the supplier's.
pub(super) fn find(
    contract: &Contract,
    rows: &[(usize, &ContractRow)],
    chosen: &[Vec<usize>],
) -> Vec<Found> {
    let terms = &contract.terms;
    let fit = |term: &ContractTerm, row: &ContractRow| match &term.once {
        Some(once) => fit_agreement(term, once.due, row),
        None => fit(term, row),
    };
    let mut found: Vec<Found> = chosen
        .iter()
        .map(|rows| Found {
            rows: rows.clone(),
            possible: Vec::new(),
        })
        .collect();
    let mut used: BTreeSet<usize> = chosen.iter().flatten().copied().collect();
    // Every pair that is likely, the best first.
    let mut pairs: Vec<(u8, usize, usize)> = Vec::new();
    for (term, own) in terms.iter().enumerate() {
        for (index, row) in rows {
            if let Some(Fit::Likely(score)) = fit(own, row) {
                pairs.push((score, term, *index));
            }
        }
    }
    pairs.sort_unstable_by_key(|(score, term, row)| (std::cmp::Reverse(*score), *term, *row));
    for same in pairs.chunk_by(|a, b| a.0 == b.0) {
        let open: Vec<(usize, usize)> = same
            .iter()
            .filter(|(_, term, row)| {
                let term = found.get(*term);
                let is_open =
                    term.is_some_and(|term| term.rows.is_empty() && term.possible.is_empty());
                is_open && !used.contains(row)
            })
            .map(|(_, term, row)| (*term, *row))
            .collect();
        for (term, row) in &open {
            let is_only = open.iter().filter(|(a, b)| a == term || b == row).count() == 1;
            let Some(own) = found.get_mut(*term) else {
                continue;
            };
            if is_only {
                own.rows.push(*row);
            } else {
                own.possible.push(*row);
            }
        }
        used.extend(open.iter().map(|(_, row)| *row));
    }
    for (own, term) in found.iter_mut().zip(terms) {
        if own.rows.is_empty() && own.possible.is_empty() {
            let open = rows.iter().filter(|(index, _)| !used.contains(index));
            let fits = open.filter(|(_, row)| fit(term, row).is_some());
            own.possible.extend(fits.map(|(index, _)| *index));
        }
    }
    found
}
