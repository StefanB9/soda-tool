//! Saves a new file without ever replacing one.

use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::Path,
};

use anyhow::{Context, Result};

use crate::error::ExcelError;

/// Writes `bytes` to a new file at `path`; refuses if there is already one.
pub fn save_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return Err(ExcelError::AlreadyExists(path.to_owned()).into());
        }
        Err(error) => {
            return Err(error).with_context(|| format!("cannot create {}", path.display()));
        }
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    if let Err(error) = written {
        drop(file);
        // Half a workbook is worse than none; the write error matters more
        // than a failed clean-up.
        let _ = fs::remove_file(path);
        return Err(error).with_context(|| format!("cannot write {}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use super::*;

    #[test]
    fn test_save_new_never_replaces_a_file() -> Result<()> {
        let path = env::temp_dir().join(format!("soda-excel-save-{}.bin", process::id()));
        let first = save_new(&path, b"first");
        let second = save_new(&path, b"second");
        let content = fs::read(&path);
        fs::remove_file(&path)?;
        first?;
        assert_eq!(content?, b"first");
        assert_eq!(
            second.err().and_then(|error| error.downcast_ref().cloned()),
            Some(ExcelError::AlreadyExists(path))
        );
        Ok(())
    }

    #[test]
    fn test_save_new_reports_a_missing_folder() {
        let path = env::temp_dir()
            .join("soda-excel-no-such-folder")
            .join("a.bin");
        assert!(save_new(&path, b"x").is_err());
    }
}
