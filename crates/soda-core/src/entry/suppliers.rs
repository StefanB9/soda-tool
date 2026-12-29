//! The suppliers of new conditions, also those without rows.

use std::collections::BTreeSet;

use super::{EntryBook, EntryField};
use crate::known::KnownSuppliers;

/// A name's letters and digits.
fn letters(name: &str) -> String {
    let letters = name.chars().filter(|letter| letter.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

impl EntryBook {
    /// Adds what is known about suppliers without rows.
    #[must_use]
    pub fn with_suppliers(mut self, known: KnownSuppliers) -> Self {
        self.known = known;
        self
    }

    /// The only supplier of the workbook whose name means the same as another
    /// spelling, or starts it or is started by it.
    pub fn supplier_named(&self, name: &str) -> Option<&str> {
        /// Shorter names start too many others.
        const LEAST: usize = 4;
        let name = letters(name);
        let own = self.with_rows();
        let known: BTreeSet<&str> = self.known.names().collect();
        let mut all = own.iter().chain(&known);
        let same = all.find(|own| letters(own) == name);
        same.copied().or_else(|| {
            let is_alike = |own: &&&str| {
                let own = letters(own);
                own.len().min(name.len()) >= LEAST
                    && (own.starts_with(&name) || name.starts_with(&own))
            };
            // Most tickets are about a supplier with rows.
            let mut names = [&own, &known].into_iter();
            let alike: Vec<&str> = names
                .find_map(|names| {
                    let alike: Vec<_> = names.iter().filter(is_alike).copied().collect();
                    (!alike.is_empty()).then_some(alike)
                })
                .unwrap_or_default();
            match alike.as_slice() {
                [only] => Some(*only),
                _ => None,
            }
        })
    }

    fn with_rows(&self) -> BTreeSet<&str> {
        let own = self.rows.iter().map(|row| row.get(EntryField::Supplier));
        own.filter(|own| !own.is_empty()).collect()
    }

    /// Every supplier's name in order, also of those without rows.
    pub fn all_suppliers(&self) -> Vec<&str> {
        let own = self.with_rows();
        let spelled: BTreeSet<String> = own.iter().map(|name| letters(name)).collect();
        let known = self.known.names();
        let mut all: Vec<&str> = known
            .filter(|name| !spelled.contains(&letters(name)))
            .chain(own)
            .collect();
        all.sort_by_key(|name| name.to_lowercase());
        all
    }

    /// What a field of a supplier can be: what its rows have, or else what
    /// is known about it, or else what the other rows have. Another
    /// supplier's SAP number would be wrong.
    pub fn supplier_values(&self, supplier: &str, field: EntryField) -> Vec<String> {
        let has_rows = self.rows_of(supplier).next().is_some();
        let known = self.known.values(supplier, field);
        let values = if has_rows {
            self.choices(supplier, [field])
        } else if !known.is_empty() {
            return known.into_iter().map(str::to_owned).collect();
        } else if field == EntryField::SapNumber && !supplier.is_empty() {
            return Vec::new();
        } else {
            self.choices("", [field])
        };
        let values = values.into_iter().map(|[value]| value);
        values.filter(|value| !value.is_empty()).collect()
    }
}
