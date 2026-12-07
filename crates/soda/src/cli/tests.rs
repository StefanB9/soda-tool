//! Parsing the command line.

use anyhow::{Result, bail};
use clap::CommandFactory;
use jiff::civil::date;

use super::*;

#[test]
fn test_cli_definition_is_valid() {
    Cli::command().debug_assert();
}

#[test]
fn test_cli_parses_info() -> Result<()> {
    let cli = Cli::try_parse_from(["soda", "info"])?;
    assert_eq!(cli.command, Command::Info);
    assert_eq!(cli.db, None);
    Ok(())
}

#[test]
fn test_cli_rejects_unknown_command() {
    assert!(Cli::try_parse_from(["soda", "nope"]).is_err());
}

#[test]
fn test_cli_parses_an_article_import_with_a_database() -> Result<()> {
    let cli = Cli::try_parse_from([
        "soda",
        "import",
        "articles",
        "dna.xlsm",
        "--sheet",
        "DnA",
        "--supplier",
        "Acme",
        "--contractor",
        "Retail AG",
        "--from",
        "2026-01-01",
        "--to",
        "2026-11-30",
        "--db",
        "x.db",
    ])?;
    assert_eq!(cli.db, Some(PathBuf::from("x.db")));
    let Command::Import(args) = cli.command else {
        bail!("expected an import, got {:?}", cli.command);
    };
    assert_eq!(args.source, SourceArg::Articles);
    assert_eq!(args.sheet.as_deref(), Some("DnA"));
    assert_eq!(
        (args.from, args.to),
        (Some(date(2026, 1, 1)), Some(date(2026, 11, 30)))
    );
    Ok(())
}

#[test]
fn test_cli_parses_a_base_with_filters() -> Result<()> {
    let cli = Cli::try_parse_from([
        "soda",
        "base",
        "Acme",
        "Retail AG",
        "purchases",
        "2026-01-01",
        "2026-12-31",
        "--vendor",
        "200001",
        "--vendor",
        "200002",
        "--currency",
        "USD",
    ])?;
    let Command::Base(args) = cli.command else {
        bail!("expected a base, got {:?}", cli.command);
    };
    assert_eq!(args.supplier.contractor, "Retail AG");
    assert_eq!(args.vendors, ["200001", "200002"]);
    assert_eq!(
        (args.measure, args.currency.as_str(), args.figures),
        (MeasureArg::Value, "USD", false)
    );
    Ok(())
}

#[test]
fn test_cli_parses_a_negative_adjustment() -> Result<()> {
    let cli = Cli::try_parse_from([
        "soda",
        "adjust",
        "Acme",
        "Retail AG",
        "purchases",
        "2026-02",
        "-12.50",
        "--note",
        "credit note",
        "--replaces",
        "3",
    ])?;
    let Command::Adjust(args) = cli.command else {
        bail!("expected an adjustment, got {:?}", cli.command);
    };
    assert_eq!(args.amount, "-12.50".parse()?);
    assert_eq!(args.month, Month::new(2026, 2)?);
    assert_eq!(args.replaces, Some(3));
    Ok(())
}

#[test]
fn test_cli_parses_rates_and_figures() -> Result<()> {
    let cli = Cli::try_parse_from(["soda", "rates", "2026-01", "2026-03"])?;
    assert_eq!(
        cli.command,
        Command::Rates {
            from: Month::new(2026, 1)?,
            to: Month::new(2026, 3)?
        }
    );
    let cli = Cli::try_parse_from([
        "soda",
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
        "--note",
        "Q1 report",
    ])?;
    let Command::Figure(args) = cli.command else {
        bail!("expected a figure, got {:?}", cli.command);
    };
    assert_eq!((args.group.as_deref(), args.tonnes), (Some("Dry"), None));
    Ok(())
}
