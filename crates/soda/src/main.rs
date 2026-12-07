//! soda entry point.

mod cli;
mod commands;
mod config;
mod convert;
#[cfg(test)]
mod end_to_end;

use std::io::Write;

use anyhow::{Context, Result};
use clap::Parser;
use soda_store::{SqliteStore, SystemClock};
use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::{
    cli::{Cli, Command},
    commands::SystemFiles,
};

fn main() -> Result<()> {
    let cli = Cli::parse();
    init_tracing().context("failed to initialise tracing")?;
    if cli.command == Command::Info {
        info!(version = env!("CARGO_PKG_VERSION"), "soda");
        return Ok(());
    }
    let var = |name: &str| std::env::var(name).ok();
    let path = config::database_path(cli.db, var)?;
    let actor = config::actor(var)?;
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let runtime = config::runtime()?;
    runtime.block_on(async {
        let store = SqliteStore::open(&path, SystemClock, actor).await?;
        let mut out = std::io::stdout().lock();
        let result = commands::run(cli.command, &store, &SystemFiles, &mut out).await;
        out.flush().context("cannot write the output")?;
        store.close().await;
        result
    })
}

/// Logs to the console; `RUST_LOG` overrides the default filter.
fn init_tracing() -> Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new("info,soda=debug,soda_core=debug"))
        .context("invalid log filter")?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init()
        .map_err(|error| anyhow::anyhow!(error))
        .context("a global subscriber is already set")
}
