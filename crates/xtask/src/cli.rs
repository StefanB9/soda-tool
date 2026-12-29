//! Command-line interface of the tooling.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use soda_excel::Change;

use crate::try_write::parse_change;

/// Project tooling.
#[derive(Debug, Parser)]
#[command(name = "xtask", about)]
pub(crate) struct Cli {
    /// The task.
    #[command(subcommand)]
    pub(crate) command: Command,
}

/// Tasks.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub(crate) enum Command {
    /// The pre-merge checks: fmt, clippy, check and nextest, stopping at the
    /// first failure.
    Check,
    /// Deletes the app's database on this computer, with every decision in it.
    /// There is no copy: back up soda.db first if you still need it.
    Clean,
    /// Builds "Baking SODA.exe" as a single file that runs on other Windows
    /// computers.
    Package,
    /// Changes cells in a copy of a workbook, saves it as a new file and lists
    /// the parts that differ.
    TryWrite {
        /// The workbook to read; it is not changed.
        input: PathBuf,
        /// The new file.
        output: PathBuf,
        /// A cell and its new content: "Sheet!H7=123.45", "Sheet!H7=text",
        /// "Sheet!H7==A1*2" for a formula, or "Sheet!H7=" to clear it.
        #[arg(long = "set", value_name = "SHEET!CELL=VALUE", value_parser = parse_change, required = true)]
        changes: Vec<Change>,
    },
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn test_cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn test_cli_parses_try_write() -> Result<()> {
        let args = ["xtask", "try-write", "in.xlsm", "out.xlsm"];
        assert!(Cli::try_parse_from(args).is_err(), "nothing to change");
        let cli = Cli::try_parse_from(
            args.into_iter()
                .chain(["--set", "A!B2=1", "--set", "A!B3="]),
        )?;
        assert_eq!(
            cli.command,
            Command::TryWrite {
                input: "in.xlsm".into(),
                output: "out.xlsm".into(),
                changes: vec![parse_change("A!B2=1")?, parse_change("A!B3=")?],
            }
        );
        Ok(())
    }

    #[test]
    fn test_cli_parses_package() -> Result<()> {
        assert_eq!(
            Cli::try_parse_from(["xtask", "package"])?.command,
            Command::Package
        );
        Ok(())
    }

    #[test]
    fn test_cli_parses_clean() -> Result<()> {
        assert_eq!(
            Cli::try_parse_from(["xtask", "clean"])?.command,
            Command::Clean
        );
        Ok(())
    }

    #[test]
    fn test_cli_parses_check() -> Result<()> {
        assert_eq!(
            Cli::try_parse_from(["xtask", "check"])?.command,
            Command::Check
        );
        Ok(())
    }
}
