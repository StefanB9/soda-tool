//! `cargo xtask check`: the pre-merge checklist (CLAUDE.md).

use anyhow::{Result, bail};
use tracing::info;

use crate::{
    db,
    host::{Host, Invocation},
};

/// The checks, in order: the cheapest first.
pub(crate) const STEPS: [&[&str]; 4] = [
    &["fmt", "--all", "--", "--check"],
    &[
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ],
    &["check", "--workspace", "--all-targets"],
    &["nextest", "run", "--workspace"],
];

/// Runs every step with `cargo`, then checks the store's query metadata
/// against a scratch database at `url`; fails at the first step that fails.
pub(crate) fn run(host: &mut impl Host, cargo: &str, url: &str) -> Result<()> {
    for step in STEPS {
        let name = step.join(" ");
        info!(step = %name, "running");
        if !host.run(&Invocation::new(cargo, step))? {
            bail!("cargo {name} failed");
        }
    }
    db::check(host, cargo, url)?;
    info!("all checks passed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::*;
    use crate::host::test_support::MockHost;

    const URL: &str = "sqlite:scratch.db";

    #[test]
    fn test_check_runs_every_step_in_order() -> Result<()> {
        let mut host = MockHost::default();
        run(&mut host, "cargo", URL)?;
        assert_eq!(
            host.calls,
            [
                "[.] cargo fmt --all -- --check",
                "[.] cargo clippy --workspace --all-targets -- -D warnings",
                "[.] cargo check --workspace --all-targets",
                "[.] cargo nextest run --workspace",
                "[.] DATABASE_URL=sqlite:scratch.db sqlx database reset -y --source \
                 crates/soda-store/migrations",
                "[crates/soda-store] DATABASE_URL=sqlite:scratch.db SQLX_OFFLINE=false cargo sqlx \
                 prepare --check -- --all-targets",
            ]
        );
        Ok(())
    }

    #[test]
    fn test_check_stops_at_the_first_failure() {
        let mut host = MockHost {
            fail_at: Some(1),
            ..MockHost::default()
        };
        let result = run(&mut host, "cargo", URL);
        assert!(result.is_err_and(|error| error.to_string().contains("clippy")));
        assert_eq!(host.calls.len(), 2, "nothing runs after the failing step");
    }
}
