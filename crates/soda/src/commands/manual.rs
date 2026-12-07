//! Hand-entered data: contractors, figures and adjustments.

use std::io::Write;

use anyhow::{Context, Result};
use soda_core::{
    CompanyCode, Contractor, Currency, Money, Period, ProductGroup, PurchasingOrg, Tonnes, VendorNo,
};
use soda_store::{AdjustmentId, ContractorEntry, NewAdjustment, NewFigure, Repository};

use super::{base_kind, base_name, supplier};
use crate::cli::{AdjustArgs, FigureArgs, SupplierArgs};

pub(super) async fn contractor(
    code: &str,
    name: &str,
    org: &str,
    store: &impl Repository,
) -> Result<()> {
    store
        .set_contractor(&ContractorEntry {
            company_code: CompanyCode::new(code)?,
            contractor: Contractor::new(name)?,
            purchasing_org: PurchasingOrg::new(org)?,
        })
        .await
}

pub(super) async fn contractors(store: &impl Repository, out: &mut impl Write) -> Result<()> {
    for entry in store.contractors().await? {
        writeln!(
            out,
            "{}  {}  {}",
            entry.company_code, entry.contractor, entry.purchasing_org
        )?;
    }
    Ok(())
}

pub(super) async fn figure(
    args: &FigureArgs,
    store: &impl Repository,
    out: &mut impl Write,
) -> Result<()> {
    let currency = Currency::from_code(&args.currency)?;
    let figure = NewFigure {
        supplier: supplier(&args.supplier)?,
        base: base_kind(args.base),
        product_group: args.group.as_deref().map(ProductGroup::new).transpose()?,
        period: Period::new(args.from, args.to).context("invalid date range")?,
        value: args.amount.map(|amount| Money::new(amount, currency)),
        tonnes: args.tonnes.map(Tonnes::new),
        note: args.note.clone(),
    };
    let id = store.enter_figure(&figure).await?;
    writeln!(out, "Entered figure {id}.")?;
    Ok(())
}

pub(super) async fn figures(
    args: &SupplierArgs,
    store: &impl Repository,
    out: &mut impl Write,
) -> Result<()> {
    for stored in store.figures(&supplier(args)?).await? {
        let figure = &stored.figure;
        let group = figure
            .product_group
            .as_ref()
            .map_or("all groups", ProductGroup::as_str);
        write!(
            out,
            "{}  {}  {group}  {}",
            stored.id,
            base_name(figure.base),
            figure.period
        )?;
        if let Some(value) = figure.value {
            write!(out, "  {} {}", value.amount().normalize(), value.currency())?;
        }
        if let Some(tonnes) = figure.tonnes {
            write!(out, "  {} t", tonnes.value().normalize())?;
        }
        writeln!(out, "  {} ({})", figure.note, stored.created_by)?;
    }
    Ok(())
}

pub(super) async fn adjust(
    args: &AdjustArgs,
    store: &impl Repository,
    out: &mut impl Write,
) -> Result<()> {
    let adjustment = NewAdjustment {
        supplier: supplier(&args.supplier)?,
        base: base_kind(args.base),
        vendor: args.vendor.as_deref().map(VendorNo::new).transpose()?,
        month: args.month,
        amount: Money::new(args.amount, Currency::from_code(&args.currency)?),
        note: args.note.clone(),
    };
    let replaces = args.replaces.map(AdjustmentId::new);
    let id = store.add_adjustment(&adjustment, replaces).await?;
    match replaces {
        Some(old) => writeln!(out, "Entered adjustment {id}, replacing {old}.")?,
        None => writeln!(out, "Entered adjustment {id}.")?,
    }
    Ok(())
}

pub(super) async fn adjustments(
    args: &SupplierArgs,
    store: &impl Repository,
    out: &mut impl Write,
) -> Result<()> {
    for stored in store.adjustments(&supplier(args)?).await? {
        let entered = &stored.adjustment;
        write!(
            out,
            "{}  {}  {}",
            stored.id,
            base_name(entered.base),
            entered.month
        )?;
        if let Some(vendor) = &entered.vendor {
            write!(out, "  vendor {vendor}")?;
        }
        writeln!(
            out,
            "  {} {}  {} ({})",
            entered.amount.amount().normalize(),
            entered.amount.currency(),
            entered.note,
            stored.created_by
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::super::test_support::{MemoryFiles, soda, store, within};

    #[tokio::test]
    async fn test_contractors_are_set_and_listed() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, MemoryFiles::default());
            soda(&store, &files, &["contractor", "2000", "Retail SE", "ORG2"]).await?;
            soda(&store, &files, &["contractor", "1000", "Retail AG", "ORG1"]).await?;
            let out = soda(&store, &files, &["contractors"]).await?;
            assert_eq!(out, "1000  Retail AG  ORG1\n2000  Retail SE  ORG2\n");
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_figures_are_entered_and_listed() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, MemoryFiles::default());
            let out = soda(
                &store,
                &files,
                &[
                    "figure",
                    "Acme",
                    "Retail AG",
                    "sales",
                    "2026-01-01",
                    "2026-03-31",
                    "--group",
                    "Dry",
                    "--amount",
                    "100",
                    "--tonnes",
                    "2",
                    "--note",
                    "Q1 report",
                ],
            )
            .await?;
            assert_eq!(out, "Entered figure F1.\n");
            let out = soda(&store, &files, &["figures", "Acme", "Retail AG"]).await?;
            assert_eq!(
                out,
                "F1  sales  Dry  2026-01-01..=2026-03-31  100 EUR  2 t  Q1 report (tester)\n"
            );
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_adjustments_are_entered_replaced_and_listed() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, MemoryFiles::default());
            let adjust = [
                "adjust",
                "Acme",
                "Retail AG",
                "purchases",
                "2026-02",
                "-10",
                "--note",
                "credit",
            ];
            assert_eq!(
                soda(&store, &files, &adjust).await?,
                "Entered adjustment A1.\n"
            );
            let mut replace = adjust.to_vec();
            replace.extend(["--replaces", "1", "--vendor", "200001"]);
            replace[5] = "-12";
            assert_eq!(
                soda(&store, &files, &replace).await?,
                "Entered adjustment A2, replacing A1.\n"
            );
            let out = soda(&store, &files, &["adjustments", "Acme", "Retail AG"]).await?;
            assert_eq!(
                out,
                "A2  purchases  2026-02  vendor 200001  -12 EUR  credit (tester)\n"
            );
            Ok(())
        })
        .await
    }
}
