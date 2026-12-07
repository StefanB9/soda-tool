//! `cargo xtask db-prepare`: refreshes the store's compile-time query
//! metadata (`crates/soda-store/.sqlx`) against a scratch database; the check
//! variant fails when the committed metadata is stale. Needs `sqlx-cli`.

use std::path::Path;

use anyhow::{Result, bail};
use tracing::info;

use crate::host::{Host, Invocation};

const STORE: &str = "crates/soda-store";
const MIGRATIONS: &str = "crates/soda-store/migrations";
const INSTALL: &str = "cargo install sqlx-cli --no-default-features --features sqlite";

/// The scratch database under the workspace's `target` directory.
pub(crate) fn scratch_url(root: &Path) -> String {
    let path = root.join("target").join("sqlx-prepare.db");
    format!("sqlite:{}", path.display().to_string().replace('\\', "/"))
}

/// Rebuilds the scratch database from the migrations and rewrites `.sqlx`.
pub(crate) fn prepare(host: &mut impl Host, cargo: &str, url: &str) -> Result<()> {
    reset(host, url)?;
    info!("writing the query metadata");
    run_prepare(
        host,
        cargo,
        url,
        &["sqlx", "prepare", "--", "--all-targets"],
    )
}

/// Rebuilds the scratch database and fails if `.sqlx` does not match it.
pub(crate) fn check(host: &mut impl Host, cargo: &str, url: &str) -> Result<()> {
    reset(host, url)?;
    info!("comparing the query metadata");
    run_prepare(
        host,
        cargo,
        url,
        &["sqlx", "prepare", "--check", "--", "--all-targets"],
    )
}

fn reset(host: &mut impl Host, url: &str) -> Result<()> {
    info!("resetting the scratch database");
    let env = [("DATABASE_URL", url)];
    let args = ["database", "reset", "-y", "--source", MIGRATIONS];
    let invocation = Invocation {
        env: &env,
        ..Invocation::new("sqlx", &args)
    };
    if !host.run(&invocation)? {
        bail!("cannot reset the scratch database; is sqlx-cli installed? ({INSTALL})");
    }
    Ok(())
}

fn run_prepare(host: &mut impl Host, cargo: &str, url: &str, args: &[&str]) -> Result<()> {
    let env = [("DATABASE_URL", url), ("SQLX_OFFLINE", "false")];
    let invocation = Invocation {
        dir: STORE,
        env: &env,
        ..Invocation::new(cargo, args)
    };
    if !host.run(&invocation)? {
        bail!(
            "cargo {} failed: run `cargo xtask db-prepare` and commit .sqlx",
            args.join(" ")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::*;
    use crate::host::test_support::MockHost;

    const URL: &str = "sqlite:C:/repo/target/sqlx-prepare.db";

    #[test]
    fn test_prepare_resets_the_scratch_database_then_writes_the_metadata() -> Result<()> {
        let mut host = MockHost::default();
        prepare(&mut host, "cargo", URL)?;
        assert_eq!(
            host.calls,
            [
                "[.] DATABASE_URL=sqlite:C:/repo/target/sqlx-prepare.db sqlx database reset -y \
                 --source crates/soda-store/migrations",
                "[crates/soda-store] DATABASE_URL=sqlite:C:/repo/target/sqlx-prepare.db \
                 SQLX_OFFLINE=false cargo sqlx prepare -- --all-targets",
            ]
        );
        Ok(())
    }

    #[test]
    fn test_check_compares_the_metadata_instead_of_writing_it() -> Result<()> {
        let mut host = MockHost::default();
        check(&mut host, "cargo", URL)?;
        assert_eq!(
            host.calls.last().map(String::as_str),
            Some(
                "[crates/soda-store] DATABASE_URL=sqlite:C:/repo/target/sqlx-prepare.db \
                 SQLX_OFFLINE=false cargo sqlx prepare --check -- --all-targets"
            )
        );
        Ok(())
    }

    #[test]
    fn test_prepare_stops_when_the_database_cannot_be_reset() {
        let mut host = MockHost {
            fail_at: Some(0),
            ..MockHost::default()
        };
        let result = prepare(&mut host, "cargo", URL);
        assert!(result.is_err_and(|error| error.to_string().contains("sqlx-cli")));
        assert_eq!(host.calls.len(), 1);
    }

    #[test]
    fn test_scratch_url_uses_forward_slashes() {
        assert_eq!(
            scratch_url(std::path::Path::new(r"C:\repo")),
            "sqlite:C:/repo/target/sqlx-prepare.db"
        );
    }
}
