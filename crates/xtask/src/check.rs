//! `cargo xtask check`: the pre-merge checklist (CLAUDE.md).

use anyhow::{Result, bail};
use tracing::info;

use crate::host::Host;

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

/// Runs every step with `cargo`; fails at the first step that fails.
pub(crate) fn run(host: &mut impl Host, cargo: &str) -> Result<()> {
    for step in STEPS {
        let name = step.join(" ");
        info!(step = %name, "running");
        if !host.run(cargo, step)? {
            bail!("cargo {name} failed");
        }
    }
    info!("all checks passed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::Result;

    use super::*;

    /// Records the commands; fails the one at `fail_at`, if any.
    struct MockHost {
        calls: Vec<String>,
        fail_at: Option<usize>,
    }

    impl Host for MockHost {
        fn run(&mut self, program: &str, args: &[&str]) -> Result<bool> {
            let ok = self.fail_at != Some(self.calls.len());
            self.calls.push(format!("{program} {}", args.join(" ")));
            Ok(ok)
        }
    }

    #[test]
    fn test_check_runs_every_step_in_order() -> Result<()> {
        let mut host = MockHost {
            calls: Vec::new(),
            fail_at: None,
        };
        run(&mut host, "cargo")?;
        assert_eq!(
            host.calls,
            [
                "cargo fmt --all -- --check",
                "cargo clippy --workspace --all-targets -- -D warnings",
                "cargo check --workspace --all-targets",
                "cargo nextest run --workspace",
            ]
        );
        Ok(())
    }

    #[test]
    fn test_check_stops_at_the_first_failure() {
        let mut host = MockHost {
            calls: Vec::new(),
            fail_at: Some(1),
        };
        let result = run(&mut host, "cargo");
        assert!(result.is_err_and(|error| error.to_string().contains("clippy")));
        assert_eq!(host.calls.len(), 2, "nothing runs after the failing step");
    }
}
