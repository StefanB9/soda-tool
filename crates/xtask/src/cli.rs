//! Command-line interface of the tooling.

use clap::{Parser, Subcommand};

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
    fn test_cli_parses_check() -> Result<()> {
        assert_eq!(
            Cli::try_parse_from(["xtask", "check"])?.command,
            Command::Check
        );
        Ok(())
    }
}
