//! Processes behind a trait, so tasks are tested with mocks.

use std::process::Command;

use anyhow::{Context, Result};

/// Runs programs.
pub(crate) trait Host {
    /// Runs `program` with `args` to completion; true if it succeeded.
    fn run(&mut self, program: &str, args: &[&str]) -> Result<bool>;
}

/// The real system.
pub(crate) struct SystemHost;

impl Host for SystemHost {
    fn run(&mut self, program: &str, args: &[&str]) -> Result<bool> {
        let status = Command::new(program)
            .args(args)
            .status()
            .with_context(|| format!("cannot run {program} {}", args.join(" ")))?;
        Ok(status.success())
    }
}
