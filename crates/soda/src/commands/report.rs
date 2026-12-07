//! `soda batches`, `soda base`, `soda rates` and `soda mapping`: what the
//! store holds.

use std::io::Write;

use anyhow::{Context, Result};
use soda_core::{
    Country, Currency, Filter, Measure, Month, Owner, Period, ProductGroup, Scope, VendorNo,
};
use soda_store::{BaseSource, Repository};

use super::{base_kind, base_name, supplier};
use crate::cli::{BaseArgs, MeasureArg};

pub(super) async fn batches(store: &impl Repository, out: &mut impl Write) -> Result<()> {
    for batch in store.batches().await? {
        write!(out, "{}  {}", batch.id, batch.source)?;
        if let Some(scope) = &batch.scope {
            write!(out, " ({scope})")?;
        }
        write!(
            out,
            "  {} [{}]  {} rows",
            batch.file, batch.sheet, batch.rows
        )?;
        if let (Some(first), Some(last)) = (batch.months.first(), batch.months.last()) {
            write!(out, "  {first} to {last}")?;
        }
        writeln!(out, "  {} {}", batch.created_by, batch.created_at)?;
        if !batch.replaced_by.is_empty() {
            let replaced: Vec<String> = batch
                .replaced_by
                .iter()
                .map(|(month, id)| format!("{month} by {id}"))
                .collect();
            writeln!(out, "    replaced: {}", replaced.join(", "))?;
        }
    }
    Ok(())
}

pub(super) async fn base(
    args: &BaseArgs,
    store: &impl Repository,
    out: &mut impl Write,
) -> Result<()> {
    let supplier = supplier(&args.supplier)?;
    let kind = base_kind(args.base);
    let groups = filter("product group", &args.groups, |g| ProductGroup::new(g))?;
    let countries = filter("country", &args.countries, |code: &String| {
        Country::from_code(code)
    })?;
    let scope = Scope::new(supplier.clone(), kind, groups, countries)?.with_vendors(filter(
        "vendor",
        &args.vendors,
        |v| VendorNo::new(v),
    )?)?;
    let period = Period::new(args.from, args.to).context("invalid date range")?;
    let currency = Currency::from_code(&args.currency)?;
    let (measure, measured) = match args.measure {
        MeasureArg::Value => (Measure::Value, format!("value in {currency}")),
        MeasureArg::Tonnes => (Measure::Tonnes, "tonnes".to_owned()),
    };
    let (source, from) = if args.figures {
        (BaseSource::Figures, "supplier figures")
    } else {
        (BaseSource::Imported, "imported rows")
    };
    let report = store
        .base_series(&scope, measure, period, currency, source)
        .await?;
    writeln!(
        out,
        "{supplier}, {}, {measured}, {period}, {from}",
        base_name(kind)
    )?;
    for bucket in report.series.buckets() {
        let amount = match measure {
            Measure::Value => bucket.value().amount(),
            Measure::Tonnes => bucket.tonnes().value(),
        };
        writeln!(out, "  {}  {}", bucket.period(), amount.normalize())?;
    }
    writeln!(
        out,
        "  total  {}",
        report.series.total(measure)?.normalize()
    )?;
    if !report.unusable.is_empty() {
        writeln!(out, "Left out ({}):", report.unusable.len())?;
        for row in &report.unusable {
            writeln!(out, "  {}: {}", row.origin, row.reason)?;
        }
    }
    Ok(())
}

pub(super) async fn rates(
    first: Month,
    last: Month,
    store: &impl Repository,
    out: &mut impl Write,
) -> Result<()> {
    for rate in store.rates(first, last).await? {
        writeln!(
            out,
            "{}  {}  {}  {}  {}",
            rate.month,
            rate.currency,
            rate.rate.normalize(),
            rate.status,
            rate.batch
        )?;
    }
    Ok(())
}

pub(super) async fn mapping(store: &impl Repository, out: &mut impl Write) -> Result<()> {
    for entry in store.mapping().await? {
        let owner = match &entry.owner {
            Owner::PurchasingOrg(org) => format!("org {org}"),
            Owner::Contractor(contractor) => format!("contractor {contractor}"),
        };
        writeln!(out, "{}  {}  {owner}", entry.main_supplier, entry.supplier)?;
    }
    Ok(())
}

/// A filter including the listed members, or no restriction if none.
fn filter<T: Ord, E>(
    dimension: &'static str,
    members: &[String],
    make: impl Fn(&String) -> Result<T, E>,
) -> Result<Filter<T>>
where
    E: std::error::Error + Send + Sync + 'static,
{
    if members.is_empty() {
        return Ok(Filter::all());
    }
    let members = members
        .iter()
        .map(|member| make(member).with_context(|| format!("invalid {dimension} {member:?}")))
        .collect::<Result<Vec<T>>>()?;
    Ok(Filter::include(dimension, members)?)
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::super::test_support::{
        Cell::{N, T},
        MemoryFiles, files as named, purchase_workbook, soda, store, within, xlsx,
    };

    fn files() -> Result<MemoryFiles> {
        let purchases = purchase_workbook(&[
            (1.0, "1000", "200001", "Acme", 100.0),
            (2.0, "1000", "200001", "Acme", 50.5),
            (2.0, "9999", "200001", "Acme", 7.0),
        ])?;
        let rates = xlsx(&[(
            "x-rates",
            &[
                &[T("Month"), T("USD"), T("p/f")],
                &[T("2026-01"), N(1.17), T("final")],
            ],
        )])?;
        Ok(named(vec![("ekv.xlsx", purchases), ("rates.xlsx", rates)]))
    }

    #[tokio::test]
    async fn test_batches_show_replaced_months() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, files()?);
            soda(&store, &files, &["import", "purchases", "ekv.xlsx"]).await?;
            soda(&store, &files, &["import", "purchases", "ekv.xlsx"]).await?;
            let out = soda(&store, &files, &["batches"]).await?;
            assert_eq!(
                out,
                "#1  purchases  ekv.xlsx [EKV]  3 rows  2026-01 to 2026-02  tester \
                 1970-01-01T00:00:00Z\n\x20   replaced: 2026-01 by #2, 2026-02 by #2\n#2  \
                 purchases  ekv.xlsx [EKV]  3 rows  2026-01 to 2026-02  tester \
                 1970-01-01T00:00:00Z\n"
            );
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_base_shows_months_total_and_rows_left_out() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, files()?);
            soda(&store, &files, &["contractor", "1000", "Retail AG", "ORG1"]).await?;
            soda(&store, &files, &["import", "purchases", "ekv.xlsx"]).await?;
            let out = soda(
                &store,
                &files,
                &[
                    "base",
                    "Acme",
                    "Retail AG",
                    "purchases",
                    "2026-01-01",
                    "2026-12-31",
                ],
            )
            .await?;
            assert_eq!(
                out,
                "Acme-Retail AG, purchases, value in EUR, 2026-01-01..=2026-12-31, imported \
                 rows\n\x20 2026-01-01..=2026-01-31  100\n\x20 2026-02-01..=2026-02-28  \
                 50.5\n\x20 total  150.5\nLeft out (1):\n\x20 purchases batch #1 row 4: no \
                 contractor for company code 9999\n"
            );
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_rates_list_the_current_rates() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, files()?);
            soda(&store, &files, &["import", "rates", "rates.xlsx"]).await?;
            let out = soda(&store, &files, &["rates", "2026-01", "2026-12"]).await?;
            assert_eq!(out, "2026-01  USD  1.17  final  #1\n");
            Ok(())
        })
        .await
    }
}
