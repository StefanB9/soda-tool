//! Command-line interface.

use clap::{Parser, Subcommand};

/// soda-tool command-line runner.
#[derive(Debug, Parser)]
#[command(name = "soda", version, about)]
pub(crate) struct Cli {
    /// What to do.
    #[command(subcommand)]
    pub(crate) command: Command,
}

/// Top-level subcommands.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub(crate) enum Command {
    /// Log the version and exit.
    Info,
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
    fn test_cli_parses_info() -> Result<()> {
        let cli = Cli::try_parse_from(["soda", "info"])?;
        assert_eq!(cli.command, Command::Info);
        Ok(())
    }

    #[test]
    fn test_cli_rejects_unknown_command() {
        assert!(Cli::try_parse_from(["soda", "nope"]).is_err());
    }
}
