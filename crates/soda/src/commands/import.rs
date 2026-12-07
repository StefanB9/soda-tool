//! `soda import` and `soda map`: workbooks into the store.

use std::{collections::BTreeSet, fmt::Write as _, io::Write, path::Path};

use anyhow::{Context, Result, anyhow, bail};
use soda_core::{Contractor, Period, SupplierId, SupplierName};
use soda_import::{ImportError, Sheet, read_sheet, visible_sheet_names};
use soda_store::{BatchRows, NewBatch, Repository};

use super::Files;
use crate::{
    cli::{ImportArgs, SourceArg},
    convert,
};

/// Problems listed when an import fails; the rest are counted.
const SHOWN_PROBLEMS: usize = 20;

/// Parses a sheet and stores it as a batch.
pub(super) async fn import(
    args: &ImportArgs,
    store: &impl Repository,
    files: &impl Files,
    out: &mut impl Write,
) -> Result<()> {
    let sheet = load(files, &args.file, args.sheet.as_deref())?;
    let rows = parse(args, &sheet)?;
    let unmapped_candidates: BTreeSet<String> = match &rows {
        BatchRows::Sales { rows, .. } => rows
            .iter()
            .map(|row| row.main_supplier.as_str().to_owned())
            .collect(),
        _ => BTreeSet::new(),
    };
    let batch = NewBatch {
        file: file_name(&args.file),
        sheet: sheet.name().to_owned(),
        rows,
    };
    let receipt = store
        .record_batch(&batch)
        .await
        .context("cannot store the import")?;
    let (first, last) = (receipt.months.first(), receipt.months.last());
    write!(
        out,
        "Imported batch {} ({}): {} rows, {} months",
        receipt.id,
        batch.rows.source(),
        receipt.rows,
        receipt.months.len()
    )?;
    if let (Some(first), Some(last)) = (first, last) {
        write!(out, " from {first} to {last}")?;
    }
    writeln!(out, ".")?;
    if !receipt.replaced.is_empty() {
        let ids: Vec<String> = receipt.replaced.iter().map(ToString::to_string).collect();
        writeln!(out, "Replaced months of {}.", ids.join(", "))?;
    }
    if !unmapped_candidates.is_empty() {
        let mapped: BTreeSet<String> = store
            .mapping()
            .await?
            .into_iter()
            .map(|entry| entry.main_supplier.as_str().to_owned())
            .collect();
        let unmapped: Vec<&str> = unmapped_candidates
            .difference(&mapped)
            .map(String::as_str)
            .collect();
        if !unmapped.is_empty() {
            writeln!(out, "Not mapped yet: {}.", unmapped.join(", "))?;
        }
    }
    Ok(())
}

/// Reads a mapping sheet and records it.
pub(super) async fn map(
    file: &Path,
    sheet: Option<&str>,
    store: &impl Repository,
    files: &impl Files,
    out: &mut impl Write,
) -> Result<()> {
    let sheet = load(files, file, sheet)?;
    let entries = convert::mapping(problems(soda_import::mapping(&sheet))?);
    store
        .set_mapping(&entries)
        .await
        .context("cannot store the mapping")?;
    writeln!(out, "Mapped {} main suppliers.", entries.len())?;
    Ok(())
}

fn parse(args: &ImportArgs, sheet: &Sheet) -> Result<BatchRows> {
    Ok(match args.source {
        SourceArg::Purchases => {
            BatchRows::Purchases(convert::purchases(problems(soda_import::purchases(sheet))?))
        }
        SourceArg::Corrections => BatchRows::Corrections(convert::corrections(problems(
            soda_import::corrections(sheet),
        )?)),
        SourceArg::Sales | SourceArg::Autoship => BatchRows::Sales {
            autoship: args.source == SourceArg::Autoship,
            rows: convert::sales(problems(soda_import::sales(sheet))?),
        },
        SourceArg::Rates => BatchRows::Rates(convert::rates(problems(soda_import::rates(sheet))?)),
        SourceArg::Articles => {
            let (Some(supplier), Some(contractor), Some(from), Some(to)) =
                (&args.supplier, &args.contractor, args.from, args.to)
            else {
                bail!("an article import needs --supplier, --contractor, --from and --to");
            };
            let supplier =
                SupplierId::new(SupplierName::new(supplier)?, Contractor::new(contractor)?);
            let range = Period::new(from, to).context("invalid date range")?;
            BatchRows::ArticleTonnes {
                supplier,
                rows: convert::articles(problems(soda_import::articles(sheet))?, range)?,
            }
        }
    })
}

/// The sheet named, or the workbook's only visible sheet.
fn load(files: &impl Files, file: &Path, sheet: Option<&str>) -> Result<Sheet> {
    let bytes = files.read(file)?;
    let name = if let Some(name) = sheet {
        name.to_owned()
    } else {
        let names = visible_sheet_names(&bytes)
            .with_context(|| format!("cannot open {}", file.display()))?;
        if let [only] = names.as_slice() {
            only.clone()
        } else {
            bail!(
                "{} has several visible sheets; choose one with --sheet: {}",
                file.display(),
                names.join(", ")
            );
        }
    };
    read_sheet(&bytes, &name).with_context(|| format!("cannot read {}", file.display()))
}

/// The parsed rows, or an error listing the rows that could not be read.
fn problems<T>(parsed: Result<Vec<T>, ImportError>) -> Result<Vec<T>> {
    match parsed {
        Ok(rows) => Ok(rows),
        Err(ImportError::Rows { sheet, problems }) => {
            let mut message = format!("sheet {sheet:?}: {} rows cannot be read", problems.len());
            for problem in problems.iter().take(SHOWN_PROBLEMS) {
                message.push_str("\n  ");
                message.push_str(&problem.to_string());
            }
            if problems.len() > SHOWN_PROBLEMS {
                write!(
                    message,
                    "\n  … and {} more",
                    problems.len() - SHOWN_PROBLEMS
                )?;
            }
            Err(anyhow!(message))
        }
        Err(other) => Err(other.into()),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};

    use super::super::test_support::{
        Cell::{N, T},
        MemoryFiles, files as named, purchase_workbook, soda, store, within, xlsx,
    };

    fn files() -> Result<MemoryFiles> {
        let purchases = purchase_workbook(&[
            (1.0, "1000", "200001", "Acme", 100.0),
            (2.0, "1000", "200001", "Acme", 50.0),
        ])?;
        let two_sheets = xlsx(&[("A", &[&[T("x")]]), ("B", &[&[T("y")]])])?;
        let sales = xlsx(&[(
            "Sales",
            &[
                &[
                    T("SO Date - Year Month"),
                    T("PhyA Main Supplier"),
                    T("SO Target Country ISO Code"),
                    T("Net Sales"),
                ],
                &[T("01.2026"), N(30.0), T("DE"), N(10.0)],
                &[T("01.2026"), N(40.0), T("DE"), N(5.0)],
            ],
        )])?;
        let mapping = xlsx(&[(
            "Map",
            &[
                &[
                    T("main_supplier_id"),
                    T("Supplier (manual)"),
                    T("Pur. Org."),
                ],
                &[N(30.0), T("Acme"), T("ORG1")],
            ],
        )])?;
        let bad = purchase_workbook(&[(13.0, "1000", "200001", "Acme", 1.0)])?;
        Ok(named(vec![
            ("ekv.xlsx", purchases),
            ("two.xlsx", two_sheets),
            ("sales.xlsx", sales),
            ("map.xlsx", mapping),
            ("bad.xlsx", bad),
        ]))
    }

    #[tokio::test]
    async fn test_import_reports_the_batch() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, files()?);
            let first = soda(&store, &files, &["import", "purchases", "ekv.xlsx"]).await?;
            assert_eq!(
                first,
                "Imported batch #1 (purchases): 2 rows, 2 months from 2026-01 to 2026-02.\n"
            );
            let second = soda(
                &store,
                &files,
                &["import", "purchases", "ekv.xlsx", "--sheet", "EKV"],
            )
            .await?;
            assert!(second.ends_with("Replaced months of #1.\n"), "{second}");
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_import_needs_a_sheet_name_when_there_are_several() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, files()?);
            match soda(&store, &files, &["import", "rates", "two.xlsx"]).await {
                Err(error) => assert!(error.to_string().contains("--sheet: A, B"), "{error}"),
                Ok(out) => bail!("expected a refusal, got {out}"),
            }
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_import_ignores_hidden_sheets_when_choosing() -> Result<()> {
        within(async {
            let mut workbook = rust_xlsxwriter::Workbook::new();
            let rates = workbook.add_worksheet().set_name("x-rates")?;
            for (column, text) in ["Month", "USD", "p/f"].into_iter().enumerate() {
                rates.write_string(0, u16::try_from(column)?, text)?;
            }
            rates
                .write_string(1, 0, "2026-01")?
                .write_number(1, 1, 1.17)?
                .write_string(1, 2, "final")?;
            workbook
                .add_worksheet()
                .set_name("_com.sap.ip.bi.xl.hiddensheet")?
                .set_hidden(true);
            let files = named(vec![("rates.xlsx", workbook.save_to_buffer()?)]);
            let out = soda(&store().await?, &files, &["import", "rates", "rates.xlsx"]).await?;
            assert!(
                out.starts_with("Imported batch #1 (rates): 1 rows"),
                "{out}"
            );
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_import_lists_the_problem_rows() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, files()?);
            match soda(&store, &files, &["import", "purchases", "bad.xlsx"]).await {
                Err(error) => assert!(
                    format!("{error:#}").contains("row 2, column \"Posting period\""),
                    "{error:#}"
                ),
                Ok(out) => bail!("expected a refusal, got {out}"),
            }
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_article_import_needs_supplier_and_range() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, files()?);
            match soda(&store, &files, &["import", "articles", "ekv.xlsx"]).await {
                Err(error) => assert!(error.to_string().contains("--supplier"), "{error}"),
                Ok(out) => bail!("expected a refusal, got {out}"),
            }
            Ok(())
        })
        .await
    }

    #[tokio::test]
    async fn test_sales_import_names_unmapped_main_suppliers() -> Result<()> {
        within(async {
            let (store, files) = (store().await?, files()?);
            assert_eq!(
                soda(&store, &files, &["map", "map.xlsx"]).await?,
                "Mapped 1 main suppliers.\n"
            );
            let out = soda(&store, &files, &["import", "sales", "sales.xlsx"]).await?;
            assert!(out.ends_with("Not mapped yet: 40.\n"), "{out}");
            Ok(())
        })
        .await
    }
}
