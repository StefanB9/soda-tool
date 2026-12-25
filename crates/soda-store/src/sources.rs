//! Where the files are that the workbook takes its data from.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

use crate::Store;

impl Store {
    /// The files by the name of the sheet that is read from them.
    pub fn sources(&self) -> Result<BTreeMap<String, PathBuf>> {
        const CONTEXT: &str = "cannot read where the source files are";
        let mut statement = self
            .connection
            .prepare("SELECT sheet, path FROM source_file")
            .context(CONTEXT)?;
        statement
            .query_map([], |row| {
                let path: String = row.get(1)?;
                Ok((row.get(0)?, PathBuf::from(path)))
            })
            .and_then(Iterator::collect)
            .context(CONTEXT)
    }

    /// Remembers the file that has a sheet, in place of an earlier one.
    pub fn save_source(&self, sheet: &str, path: &Path) -> Result<()> {
        let path = path
            .to_str()
            .with_context(|| format!("the path {} has unusual characters", path.display()))?;
        self.connection
            .execute(
                "INSERT INTO source_file VALUES (?1, ?2)
                 ON CONFLICT (sheet) DO UPDATE SET path = excluded.path",
                [sheet, path],
            )
            .context("cannot remember where the source file is")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_save_source_replaces_the_earlier_file() -> Result<()> {
        let store = Store::in_memory()?;
        assert!(store.sources()?.is_empty());
        for (sheet, path) in [
            ("Sales", "a.xlsx"),
            ("Rates", "b.xlsx"),
            ("Sales", "ü.xlsx"),
        ] {
            store.save_source(sheet, Path::new(path))?;
        }
        let sources: Vec<_> = store.sources()?.into_iter().collect();
        assert_eq!(
            sources,
            [
                ("Rates".to_owned(), PathBuf::from("b.xlsx")),
                ("Sales".to_owned(), PathBuf::from("ü.xlsx")),
            ]
        );
        Ok(())
    }
}
