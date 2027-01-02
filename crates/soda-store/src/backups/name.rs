//! What the names of backups say.

use std::path::{Path, PathBuf};

use soda_core::date;

/// Why a backup was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BackupKind {
    /// The first start of a day.
    Daily,
    /// A change of this format.
    Format(i64),
    /// A backup took its place; counted from 1 on each day.
    Replaced(u32),
}

/// A copy of the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    /// Its file.
    pub path: PathBuf,
    /// Year, month and day.
    pub date: (u16, u8, u8),
    /// Why it was made.
    pub kind: BackupKind,
}

/// The name of a backup's file; `None` for a day that is not in the calendar.
pub(super) fn file_name(kind: BackupKind, day: u32) -> Option<String> {
    let (year, month, day) = date(day)?;
    let kind = match kind {
        BackupKind::Daily => String::new(),
        BackupKind::Format(format) => format!("-format-{format}"),
        BackupKind::Replaced(number) => format!("-replaced-{number}"),
    };
    Some(format!("soda-{year:04}-{month:02}-{day:02}{kind}.db"))
}

impl Backup {
    /// The backup in a file; `None` if it has another name.
    pub(super) fn of(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        let name = name.strip_prefix("soda-")?.strip_suffix(".db")?;
        let (day, kind) = name.split_at_checked(10)?;
        let mut parts = day.split('-');
        let date = (
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        );
        let kind = if kind.is_empty() {
            BackupKind::Daily
        } else if let Some(format) = kind.strip_prefix("-format-") {
            BackupKind::Format(format.parse().ok()?)
        } else {
            BackupKind::Replaced(kind.strip_prefix("-replaced-")?.parse().ok()?)
        };
        Some(Self {
            path: path.to_owned(),
            date,
            kind,
        })
    }

    /// Later ones are greater.
    pub(super) fn order(&self) -> ((u16, u8, u8), BackupKind) {
        (self.date, self.kind)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn test_backup_of_refuses_other_files() {
        for name in [
            "soda.db",
            "soda-2026-10-05.db.1.part",
            "soda-2026-10-05-copy.db",
            "soda-2026-10-05-format-.db",
            "soda-ä026-10-05.db",
            "notes.txt",
        ] {
            assert_eq!(Backup::of(Path::new(name)), None, "{name}");
        }
    }

    #[test]
    fn test_file_name_sorts_by_day() -> Result<()> {
        let name = file_name(BackupKind::Daily, 20_819).context("a day")?;
        assert_eq!(name, "soda-2027-01-01.db");
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_backup_of_reads_every_name(day in 0_u32..60_000, kind in 0..3, number in 1_u32..999) {
            let kind = match kind {
                0 => BackupKind::Daily,
                1 => BackupKind::Format(number.into()),
                _ => BackupKind::Replaced(number),
            };
            let name = file_name(kind, day);
            let backup = name.and_then(|name| Backup::of(&Path::new("folder").join(name)));
            let found = backup.map(|backup| (Some(backup.date), backup.kind));
            prop_assert_eq!(found, Some((date(day), kind)));
        }
    }
}
