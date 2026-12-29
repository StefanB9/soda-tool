//! `cargo xtask package`: `Baking SODA.exe` for other Windows computers.

use std::path::Path;

use anyhow::{Context, Result, bail};
use tracing::info;

use crate::host::{Host, Invocation};

/// Its own target directory: different flags would otherwise rebuild
/// everything on each switch between this and a normal build.
const BUILD: [&str; 8] = [
    "build",
    "--release",
    "--package",
    "soda-app",
    "--target",
    "x86_64-pc-windows-msvc",
    "--target-dir",
    "target/portable",
];

/// Where cargo puts the app.
const FOLDER: &str = "target/portable/x86_64-pc-windows-msvc/release";

/// Replaces the flags in `.cargo/config.toml`, which tune for this computer's
/// processor. `x86-64-v2` runs on any processor Windows 11 supports, and
/// `crt-static` needs no Visual C++ runtime installed.
const RUSTFLAGS: [&str; 10] = [
    "-C",
    "target-cpu=x86-64-v2",
    "-C",
    "target-feature=+crt-static",
    "-Z",
    "location-detail=none",
    "-C",
    "link-arg=/OPT:REF",
    "-C",
    "link-arg=/OPT:ICF",
];

/// Builds the app with `cargo`.
pub(crate) fn run(host: &mut impl Host, cargo: &str) -> Result<()> {
    let flags = RUSTFLAGS.join("\u{1f}");
    let env = [("CARGO_ENCODED_RUSTFLAGS", flags.as_str())];
    if !host.run(&Invocation::new(cargo, &BUILD).with_env(&env))? {
        bail!("building soda-app failed");
    }
    let folder = Path::new(FOLDER);
    let named = folder.join("Baking SODA.exe");
    // Cargo has no spaces in the names of programs.
    host.copy_file(&folder.join("soda.exe"), &named)
        .with_context(|| format!("cannot write {}", named.display()))?;
    info!("built {}", named.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;
    use crate::host::test_support::MockHost;

    #[test]
    fn test_package_builds_the_app_apart_from_other_builds() -> Result<()> {
        let mut host = MockHost::default();
        run(&mut host, "cargo")?;
        assert_eq!(
            host.calls,
            [
                "cargo build --release --package soda-app --target x86_64-pc-windows-msvc \
                 --target-dir target/portable"
            ]
        );
        Ok(())
    }

    #[test]
    fn test_package_names_the_file_like_the_app() -> Result<()> {
        let mut host = MockHost::default();
        run(&mut host, "cargo")?;
        let folder = Path::new("target/portable/x86_64-pc-windows-msvc/release");
        let copy = (folder.join("soda.exe"), folder.join("Baking SODA.exe"));
        assert_eq!(host.copies, [copy]);
        Ok(())
    }

    #[test]
    fn test_package_targets_any_computer_and_needs_no_runtime() -> Result<()> {
        let mut host = MockHost::default();
        run(&mut host, "cargo")?;
        let env = host.env.first().context("no call")?;
        let flags = env
            .iter()
            .find_map(|line| line.strip_prefix("CARGO_ENCODED_RUSTFLAGS="))
            .context("the flags are not replaced")?;
        let flags: Vec<&str> = flags.split('\u{1f}').collect();
        assert!(flags.contains(&"target-cpu=x86-64-v2"), "{flags:?}");
        assert!(flags.contains(&"target-feature=+crt-static"), "{flags:?}");
        assert!(
            !flags.iter().any(|flag| flag.contains("native")),
            "{flags:?}"
        );
        Ok(())
    }

    #[test]
    fn test_package_reports_a_failed_build() {
        let mut host = MockHost {
            fail_at: Some(0),
            ..MockHost::default()
        };
        let result = run(&mut host, "cargo");
        assert!(result.is_err_and(|error| error.to_string().contains("soda-app")));
        assert_eq!(host.copies.len(), 0);
    }
}
