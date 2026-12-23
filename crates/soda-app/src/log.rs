//! The app's log file. A window program has no console to report errors on.

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Mutex,
};

use anyhow::{Context, Result};
use tracing_subscriber::EnvFilter;

/// The app's folder in the user's local application data, given how to look
/// up an environment variable.
pub(crate) fn app_dir(var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let base = var("LOCALAPPDATA").filter(|base| !base.is_empty())?;
    Some(Path::new(&base).join("soda"))
}

/// Logs to `soda.log` in `dir`, starting afresh each time, and returns its
/// path; `RUST_LOG` overrides the default filter.
pub(crate) fn init(dir: &Path) -> Result<PathBuf> {
    let filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new("info,soda=debug"))
        .context("invalid log filter")?;
    fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let path = dir.join("soda.log");
    let file = File::create(&path).with_context(|| format!("cannot create {}", path.display()))?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(Mutex::new(file))
        .try_init()
        .map_err(|error| anyhow::anyhow!(error))
        .context("a global subscriber is already set")?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_dir_is_in_local_app_data() {
        let var = |name: &str| (name == "LOCALAPPDATA").then(|| "base".to_owned());
        assert_eq!(app_dir(var), Some(PathBuf::from("base").join("soda")));
    }

    #[test]
    fn test_app_dir_needs_a_location() {
        assert_eq!(app_dir(|_| None), None);
        assert_eq!(app_dir(|_| Some(String::new())), None);
    }
}
