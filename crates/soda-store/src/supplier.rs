//! What the user decided about supplier reports.

use anyhow::{Context, Result};
use rusqlite::{Params, Row, params};
use rust_decimal::Decimal;
use soda_core::{
    Country, GroupKey, ReportFormat, ReportKey, ReportedVat, SupplierChoices, Vat, VatKey, VatKind,
};

use crate::{Store, StoreError};

/// Every table of this module.
const TABLES: [&str; 4] = [
    "report_supplier",
    "report_row",
    "report_rates",
    "report_vat",
];

impl Store {
    /// Every saved choice.
    pub fn supplier_choices(&self) -> Result<SupplierChoices> {
        let suppliers = self.read(
            "SELECT format, reported_name, supplier_id FROM report_supplier",
            |row| Ok((report(row)?, row.get(2)?)),
        )?;
        let rows = self.read(
            "SELECT format, reported_name, product_group, row_name FROM report_row",
            |row| {
                let group = GroupKey {
                    report: report(row)?,
                    group: row.get(2)?,
                };
                Ok((group, row.get(3)?))
            },
        )?;
        let rates_count = self.read(
            "SELECT format, reported_name, rates_count FROM report_rates",
            |row| Ok((report(row)?, row.get(2)?)),
        )?;
        let vats = self.read(
            "SELECT supplier_id, row_name, country, reported, kind, rate FROM report_vat",
            |row| {
                let key = VatKey {
                    supplier_id: row.get(0)?,
                    name: row.get(1)?,
                    country: parsed(row, 2, Country::from_code)?,
                    reported: parsed(row, 3, reported)?,
                };
                let rate = parsed(row, 5, |text| text.parse().ok())?;
                Ok((key, parsed(row, 4, |kind| vat(kind, rate))?))
            },
        )?;
        Ok(SupplierChoices {
            suppliers,
            rows,
            rates_count,
            vats,
        })
    }

    /// Reads a table into a map or list.
    fn read<T, C: FromIterator<T>>(
        &self,
        select: &str,
        read: impl Fn(&Row<'_>) -> Result<T>,
    ) -> Result<C> {
        const CONTEXT: &str = "cannot read the saved choices for reports";
        let mut statement = self.connection.prepare(select).context(CONTEXT)?;
        let mut rows = statement.query([]).context(CONTEXT)?;
        let mut found = Vec::new();
        while let Some(row) = rows.next().context(CONTEXT)? {
            found.push(read(row)?);
        }
        Ok(found.into_iter().collect())
    }

    /// Saves `choices` in place of all earlier ones: all, or none if one
    /// fails.
    pub fn save_supplier_choices(&mut self, choices: &SupplierChoices) -> Result<()> {
        const CONTEXT: &str = "cannot save the choices for reports";
        let transaction = self
            .connection
            .transaction()
            .context("the database is in use")?;
        for table in TABLES {
            transaction
                .execute(&format!("DELETE FROM {table}"), [])
                .context(CONTEXT)?;
        }
        let insert = |sql: &str, values: &dyn Fn(&mut Insert<'_>) -> Result<()>| {
            values(&mut Insert(transaction.prepare(sql).context(CONTEXT)?))
        };
        insert("INSERT INTO report_supplier VALUES (?1, ?2, ?3)", &|to| {
            choices.suppliers.iter().try_for_each(|(report, id)| {
                to.add(params![format_text(report.format), report.supplier, id])
            })
        })?;
        insert("INSERT INTO report_row VALUES (?1, ?2, ?3, ?4)", &|to| {
            choices.rows.iter().try_for_each(|(key, name)| {
                let GroupKey { report, group } = key;
                to.add(params![
                    format_text(report.format),
                    report.supplier,
                    group,
                    name
                ])
            })
        })?;
        insert("INSERT INTO report_rates VALUES (?1, ?2, ?3)", &|to| {
            choices.rates_count.iter().try_for_each(|(report, count)| {
                to.add(params![format_text(report.format), report.supplier, count])
            })
        })?;
        insert(
            "INSERT INTO report_vat VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            &|to| {
                choices.vats.iter().try_for_each(|(key, vat)| {
                    to.add(params![
                        key.supplier_id,
                        key.name,
                        key.country.code(),
                        reported_text(key.reported),
                        kind_text(vat.kind()),
                        Decimal::new(vat.rate().into(), 1).to_string(),
                    ])
                })
            },
        )?;
        transaction.commit().context(CONTEXT)
    }
}

/// Adds rows to one table.
struct Insert<'a>(rusqlite::Statement<'a>);

impl Insert<'_> {
    fn add(&mut self, values: impl Params) -> Result<()> {
        self.0
            .execute(values)
            .context("cannot save a choice for reports")?;
        Ok(())
    }
}

/// A column's text, turned into what it stands for.
fn parsed<T>(row: &Row<'_>, column: usize, parse: impl Fn(&str) -> Option<T>) -> Result<T> {
    let text: String = row
        .get(column)
        .context("cannot read the saved choices for reports")?;
    Ok(parse(&text).ok_or(StoreError::BadChoice(text))?)
}

/// The report in a row's first two columns.
fn report(row: &Row<'_>) -> Result<ReportKey> {
    Ok(ReportKey {
        format: parsed(row, 0, |text| {
            [
                ReportFormat::Turnover,
                ReportFormat::InvoicesByBrand,
                ReportFormat::InvoicesByCountry,
            ]
            .into_iter()
            .find(|format| format_text(*format) == text)
        })?,
        supplier: row.get(1)?,
    })
}

fn format_text(format: ReportFormat) -> &'static str {
    match format {
        ReportFormat::Turnover => "turnover",
        ReportFormat::InvoicesByBrand => "brands",
        ReportFormat::InvoicesByCountry => "countries",
    }
}

fn reported_text(vat: ReportedVat) -> String {
    match vat {
        ReportedVat::Unknown => "unknown".to_owned(),
        ReportedVat::Domestic => "domestic".to_owned(),
        ReportedVat::CrossBorder => "cross-border".to_owned(),
        ReportedVat::Rate(percent) => percent.normalize().to_string(),
    }
}

/// The reverse of [`reported_text`].
fn reported(text: &str) -> Option<ReportedVat> {
    match text {
        "unknown" => Some(ReportedVat::Unknown),
        "domestic" => Some(ReportedVat::Domestic),
        "cross-border" => Some(ReportedVat::CrossBorder),
        percent => percent.parse().ok().map(ReportedVat::Rate),
    }
}

fn kind_text(kind: VatKind) -> &'static str {
    match kind {
        VatKind::Import => "import",
        VatKind::NotCharged => "not charged",
        VatKind::Charged => "charged",
    }
}

/// The kind of VAT with this [`kind_text`] and rate.
fn vat(kind: &str, percent: Decimal) -> Option<Vat> {
    match kind {
        "import" => Some(Vat::IMPORT),
        "not charged" => Vat::new(percent, false),
        "charged" => Vat::new(percent, true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn report(format: ReportFormat, supplier: &str) -> ReportKey {
        ReportKey {
            format,
            supplier: supplier.to_owned(),
        }
    }

    fn choices() -> Result<SupplierChoices> {
        let named = report(ReportFormat::Turnover, "Näme's");
        let brands = report(ReportFormat::InvoicesByBrand, "");
        let countries = report(ReportFormat::InvoicesByCountry, "");
        let rate = |percent: &str, charged| -> Result<Vat> {
            Vat::new(percent.parse()?, charged).context("not a rate")
        };
        let mut vats = BTreeMap::new();
        for (reported, vat) in [
            (ReportedVat::Unknown, Vat::IMPORT),
            (ReportedVat::Rate("5.5".parse()?), rate("5.5", true)?),
            (ReportedVat::Domestic, rate("21", false)?),
            (ReportedVat::CrossBorder, rate("0", false)?),
        ] {
            let key = VatKey {
                supplier_id: "4".to_owned(),
                name: String::new(),
                country: Country::Fr,
                reported,
            };
            vats.insert(key, vat);
        }
        let group = |report: &ReportKey, group: &str| GroupKey {
            report: report.clone(),
            group: group.to_owned(),
        };
        Ok(SupplierChoices {
            suppliers: BTreeMap::from([
                (named.clone(), "4".to_owned()),
                (brands.clone(), "5".to_owned()),
                (countries.clone(), "6".to_owned()),
            ]),
            rows: BTreeMap::from([
                (group(&named, "DRY"), "Dry".to_owned()),
                (group(&countries, ""), String::new()),
            ]),
            rates_count: BTreeMap::from([(named, true), (brands, false)]),
            vats,
        })
    }

    #[test]
    fn test_store_reads_back_every_supplier_choice() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert_eq!(store.supplier_choices()?, SupplierChoices::default());
        let choices = choices()?;
        store.save_supplier_choices(&choices)?;
        assert_eq!(store.supplier_choices()?, choices);
        Ok(())
    }

    #[test]
    fn test_store_forgets_removed_supplier_choices() -> Result<()> {
        let mut store = Store::in_memory()?;
        let mut choices = choices()?;
        store.save_supplier_choices(&choices)?;
        choices.vats.clear();
        choices.rows.pop_first();
        store.save_supplier_choices(&choices)?;
        assert_eq!(store.supplier_choices()?, choices);
        Ok(())
    }

    #[test]
    fn test_store_reports_a_supplier_choice_it_cannot_read() -> Result<()> {
        let store = Store::in_memory()?;
        store.connection.execute_batch(
            "PRAGMA ignore_check_constraints = 1;
             INSERT INTO report_supplier VALUES ('odd', 'x', '4');",
        )?;
        let error = store.supplier_choices().err().context("it was read")?;
        assert_eq!(
            error.downcast_ref(),
            Some(&StoreError::BadChoice("odd".to_owned()))
        );
        Ok(())
    }
}
