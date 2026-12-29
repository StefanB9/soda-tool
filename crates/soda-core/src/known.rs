//! The suppliers that the workbook knows, also those without conditions.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    check::header,
    entry::EntryField,
    error::CoreError,
    layout::{Grid, text},
    suggest::letters,
};

/// The sheets that list suppliers with their organisations.
pub const SUPPLIER_SHEETS: [&str; 2] = ["SAT File", "Quarter Estimation"];

/// The headers stand in one of the first rows.
const HEADER_ROWS: u32 = 10;

/// A supplier's name and the values it has in some fields.
type Known = (String, BTreeSet<(EntryField, String)>);

/// Suppliers with their organisations, contractors and SAP numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownSuppliers(BTreeMap<String, Known>);

impl KnownSuppliers {
    /// Adds the suppliers of a sheet. It can hold several lists next to each
    /// other; the one with the contractors counts.
    pub fn add(&mut self, grid: &impl Grid) -> Result<(), CoreError> {
        let (last_row, last_column) = grid.size();
        let find = |row| {
            let has = |name: &str, column: u32| header(grid, row, column) == name;
            let contractor = (1..=last_column).find(|column| has("Contractor", *column))?;
            let supplier = (1..contractor)
                .rev()
                .find(|column| has("Supplier (manual)", *column))?;
            let organisation = (supplier..=last_column).find(|column| has("Pur. Org.", *column))?;
            let sap = (supplier..=last_column).find(|column| has("SAP No.", *column));
            Some((row, supplier, [Some(organisation), Some(contractor), sap]))
        };
        let (head, supplier, columns) = (1..=last_row.min(HEADER_ROWS))
            .find_map(find)
            .ok_or(CoreError::MissingHeader("list of suppliers"))?;
        let fields = [
            EntryField::Organisation,
            EntryField::Contractor,
            EntryField::SapNumber,
        ];
        for row in head + 1..=last_row {
            let name = text(grid, row, supplier);
            let key = letters(&name);
            let values: Vec<_> = fields
                .into_iter()
                .zip(columns)
                .filter_map(|(field, column)| Some((field, text(grid, row, column?))))
                .filter(|(_, value)| !value.is_empty())
                .collect();
            // A total has a name only.
            if key.is_empty() || values.is_empty() {
                continue;
            }
            let (_, own) = self.0.entry(key).or_insert_with(|| (name, BTreeSet::new()));
            own.extend(values);
        }
        Ok(())
    }

    /// The names in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.values().map(|(name, _)| name.as_str())
    }

    /// The values of a supplier in a field; the spelling of its name does not
    /// matter.
    pub(crate) fn values(&self, supplier: &str, field: EntryField) -> BTreeSet<&str> {
        let own = self.0.get(&letters(supplier));
        let own = own.into_iter().flat_map(|(_, values)| values);
        own.filter(|(own, _)| *own == field)
            .map(|(_, value)| value.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;
    use crate::layout::test_support::Cells;

    /// Two lists next to each other, as in the workbook.
    fn beside() -> Cells {
        let head = [
            "Supplier (manual)",
            "Pur. Org.",
            "",
            "Supplier (manual)",
            "Contractor",
            "Pur. Org.",
        ];
        Cells::new(
            1,
            &[
                &head,
                &["Elm", "wrong", "", "Bolt", "Shop AG", "shop"],
                &["", "", "", "Cork", "Shop AG", "shop"],
                &["", "", "", "Cork", "Store Ltd", "store"],
                &["", "", "", "Grand Total", "", ""],
                &["", "", "", "", "Shop AG", "shop"],
            ],
        )
    }

    /// A list that starts further down and has the numbers.
    fn numbered() -> Cells {
        let head = ["Supplier (manual)", "SAP No.", "Contractor", "Pur. Org."];
        Cells::new(
            4,
            &[
                &head,
                &["BOLT", "9100", "Shop AG", "shop"],
                &["Cork", "9200", "Shop AG", "shop"],
                &["Dune", "", "Shop AG", "shop"],
            ],
        )
    }

    fn known() -> Result<KnownSuppliers> {
        let mut known = KnownSuppliers::default();
        known.add(&beside())?;
        known.add(&numbered())?;
        Ok(known)
    }

    #[test]
    fn test_known_suppliers_reads_the_list_with_the_contractor() -> Result<()> {
        let known = known()?;
        assert_eq!(known.names().collect::<Vec<_>>(), ["Bolt", "Cork", "Dune"]);
        Ok(())
    }

    #[test]
    fn test_known_suppliers_gives_each_value_once() -> Result<()> {
        let known = known()?;
        let values = |name, field| known.values(name, field).into_iter().collect::<Vec<_>>();
        assert_eq!(values("Bolt", EntryField::Organisation), ["shop"]);
        assert_eq!(values("bolt", EntryField::SapNumber), ["9100"]);
        assert_eq!(
            values("Cork", EntryField::Contractor),
            ["Shop AG", "Store Ltd"]
        );
        assert_eq!(values("Dune", EntryField::SapNumber), [""; 0]);
        assert_eq!(values("Elm", EntryField::Organisation), [""; 0]);
        assert_eq!(values("Bolt", EntryField::Currency), [""; 0]);
        Ok(())
    }

    #[test]
    fn test_known_suppliers_needs_the_columns() -> Result<()> {
        let mut known = KnownSuppliers::default();
        let cells = Cells::new(1, &[&["Supplier (manual)", "Pur. Org."]]);
        let error = known.add(&cells).err().context("it was accepted")?;
        assert_eq!(error, CoreError::MissingHeader("list of suppliers"));
        assert_eq!(known, KnownSuppliers::default());
        Ok(())
    }
}
