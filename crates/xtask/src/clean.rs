//! `cargo xtask clean`: the app starts with an empty database.

use std::path::Path;

use anyhow::{Context, Result};
use tracing::info;

use crate::host::Host;

/// The database and the files `SQLite` keeps next to it while it is open or
/// after a crash. A leftover one must not meet a new database. The names are
/// those of soda-app, which is no library. The database comes first: if it is
/// in use, nothing is deleted.
const FILES: [&str; 4] = ["soda.db", "soda.db-journal", "soda.db-wal", "soda.db-shm"];

/// Deletes the database in the folder for the user's local data. The log
/// stays.
pub(crate) fn run(host: &mut impl Host, local_data: Option<&str>) -> Result<()> {
    let local_data = local_data
        .filter(|folder| !folder.is_empty())
        .context("LOCALAPPDATA is not set")?;
    let folder = Path::new(local_data).join("soda");
    let mut is_empty = true;
    for name in FILES {
        let path = folder.join(name);
        if host.remove_file(&path).with_context(|| {
            format!(
                "cannot delete {}; is Baking SODA still open?",
                path.display()
            )
        })? {
            is_empty = false;
            info!("deleted {}", path.display());
        }
    }
    if is_empty {
        info!("there is no database in {}", folder.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::host::test_support::MockHost;

    fn path(name: &str) -> PathBuf {
        Path::new("local").join("soda").join(name)
    }

    #[test]
    fn test_clean_deletes_only_the_database() -> Result<()> {
        let mut host = MockHost {
            files: ["soda.db", "soda.db-wal", "soda.log"].map(path).to_vec(),
            ..MockHost::default()
        };
        run(&mut host, Some("local"))?;
        assert_eq!(host.files, [path("soda.log")]);
        run(&mut host, Some("local"))?;
        assert_eq!(host.files, [path("soda.log")], "nothing is left to delete");
        Ok(())
    }

    #[test]
    fn test_clean_needs_the_folder() {
        let mut host = MockHost::default();
        for folder in [None, Some("")] {
            let error = run(&mut host, folder).err().map(|error| error.to_string());
            assert_eq!(error.as_deref(), Some("LOCALAPPDATA is not set"));
        }
    }

    #[test]
    fn test_clean_stops_at_a_database_in_use() {
        let files = ["soda.db", "soda.db-wal"].map(path).to_vec();
        let mut host = MockHost {
            files: files.clone(),
            in_use: Some(path("soda.db")),
            ..MockHost::default()
        };
        let error = run(&mut host, Some("local")).err();
        assert!(error.is_some_and(|error| error.to_string().contains("still open")));
        assert_eq!(host.files, files);
    }
}
