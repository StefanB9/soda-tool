//! A file that exists while the app runs. If it is there at the start, the
//! app did not come to its end the last time.

use std::{
    fs::{self, File, OpenOptions, TryLockError},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

fn file(dir: &Path) -> PathBuf {
    dir.join("running")
}

/// Removes the file.
pub(super) fn forget(dir: &Path) {
    fs::remove_file(file(dir)).ok();
}

/// The file of this process.
#[derive(Debug)]
pub(crate) struct Running {
    dir: PathBuf,
    /// Locked, so that another window of the app does not take it for a left
    /// over one.
    lock: File,
}

impl Running {
    /// Says that the app runs, and whether it was interrupted the last time.
    /// There is no file for a second window.
    pub(crate) fn start(dir: &Path) -> Result<(Option<Self>, bool)> {
        const WHAT: &str = "cannot say that the app runs";
        fs::create_dir_all(dir).context(WHAT)?;
        let path = file(dir);
        let was_left = path.exists();
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
            .context(WHAT)?;
        match lock.try_lock() {
            Ok(()) => {
                let running = Self {
                    dir: dir.to_owned(),
                    lock,
                };
                Ok((Some(running), was_left))
            }
            Err(TryLockError::WouldBlock) => Ok((None, false)),
            Err(TryLockError::Error(error)) => Err(error).context(WHAT),
        }
    }

    /// Says that the app came to its end.
    pub(crate) fn end(self) {
        drop(self.lock);
        forget(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::test_support::TempDir;

    #[test]
    fn test_running_notices_an_interrupted_start() -> Result<()> {
        let dir = TempDir::new("running")?;
        let (first, interrupted) = Running::start(dir.path())?;
        assert!(!interrupted);
        let (second, interrupted) = Running::start(dir.path())?;
        assert!(second.is_none() && !interrupted, "the first one still runs");
        // The process is gone, but its file is not.
        drop(first);
        let (third, interrupted) = Running::start(dir.path())?;
        assert!(interrupted);
        third.context("no file")?.end();
        let (_, interrupted) = Running::start(dir.path())?;
        assert!(!interrupted);
        Ok(())
    }
}
