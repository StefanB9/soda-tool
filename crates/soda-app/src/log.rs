//! The app's log file. A window program has no console to report errors on.

use std::{
    fs::{self, OpenOptions},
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

/// How many starts have a log.
const KEPT: usize = 10;

/// The log of an earlier start; 0 is the current one.
fn file(dir: &Path, age: usize) -> PathBuf {
    dir.join(if age == 0 {
        "soda.log".to_owned()
    } else {
        format!("soda-{age}.log")
    })
}

/// The current log.
pub(crate) fn current(dir: &Path) -> PathBuf {
    file(dir, 0)
}

/// Makes room for a new log: each one gets a start older, and the oldest goes.
fn rotate(dir: &Path) {
    for age in (1..KEPT).rev() {
        // One that another program has open stays where it is.
        fs::rename(file(dir, age - 1), file(dir, age)).ok();
    }
}

/// Logs to `soda.log` in `dir`, keeping those of earlier starts, and returns
/// its path; `RUST_LOG` overrides the default filter.
pub(crate) fn init(dir: &Path) -> Result<PathBuf> {
    let filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new("info,soda=debug"))
        .context("invalid log filter")?;
    fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    rotate(dir);
    let path = current(dir);
    // A crash adds its reason through another handle.
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("cannot create {}", path.display()))?;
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
    use crate::book::test_support::TempDir;

    #[test]
    fn test_app_dir_is_in_local_app_data() {
        let var = |name: &str| (name == "LOCALAPPDATA").then(|| "base".to_owned());
        assert_eq!(app_dir(var), Some(PathBuf::from("base").join("soda")));
    }

    #[test]
    fn test_rotate_keeps_the_last_logs() -> Result<()> {
        let dir = TempDir::new("logs")?;
        rotate(dir.path());
        for start in 0..12 {
            rotate(dir.path());
            fs::write(current(dir.path()), start.to_string())?;
        }
        let read = |age| fs::read_to_string(file(dir.path(), age)).ok();
        assert_eq!(read(0).as_deref(), Some("11"));
        assert_eq!(read(9).as_deref(), Some("2"));
        assert_eq!(fs::read_dir(dir.path())?.count(), KEPT);
        Ok(())
    }

    #[test]
    fn test_app_dir_needs_a_location() {
        assert_eq!(app_dir(|_| None), None);
        assert_eq!(app_dir(|_| Some(String::new())), None);
    }
}
