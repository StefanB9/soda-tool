//! Copies of the database, and how it is opened with them in mind.

mod name;
#[cfg(test)]
mod tests;

use std::{
    cmp::Reverse,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process,
};

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, ErrorCode, OpenFlags};

pub use self::name::{Backup, BackupKind};
use crate::{
    Store, StoreError,
    schema::{self, LATEST},
};

/// The setting that holds the folder for second copies.
const FOLDER: &str = "backup-folder";

/// How many daily backups are kept.
const DAILY: usize = 30;

/// The database in its folder, with its backups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Database {
    file: PathBuf,
}

/// An opened database.
#[derive(Debug)]
pub struct OpenedDatabase {
    /// The database.
    pub store: Store,
    /// Why there is no backup of today, although it can be used.
    pub problem: Option<anyhow::Error>,
}

/// `path` with something added to its name.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    PathBuf::from(name)
}

/// Why a file cannot be read: one that is only in use is not damaged.
fn unusable(error: rusqlite::Error) -> anyhow::Error {
    let is_damaged = matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    );
    if is_damaged {
        StoreError::Damaged(error.to_string()).into()
    } else {
        anyhow::Error::new(error).context("SQLite cannot read it")
    }
}

/// Refuses a file that is damaged, and returns its format.
fn examine(connection: &Connection) -> Result<i64> {
    let format = schema::format(connection).map_err(unusable)?;
    if format > LATEST {
        return Err(StoreError::Newer(format).into());
    }
    let found: String = connection
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .map_err(unusable)?;
    if found != "ok" {
        return Err(StoreError::Damaged(found).into());
    }
    Ok(format)
}

/// Writes a copy that is complete or not there at all.
fn back_up(connection: &Connection, target: &Path) -> Result<()> {
    let partial = with_suffix(target, &format!(".{}.part", process::id()));
    let text = partial.to_str().context("the folder's name is unusual")?;
    // A leftover of a crash.
    fs::remove_file(&partial).ok();
    connection
        .execute("VACUUM INTO ?1", [text])
        .with_context(|| format!("cannot write {}", partial.display()))?;
    fs::rename(&partial, target).with_context(|| format!("cannot write {}", target.display()))
}

/// The backups in a folder, the newest first; none if there is no folder.
fn list(folder: &Path) -> Result<Vec<Backup>> {
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let context = || format!("cannot read {}", folder.display());
    let mut backups = Vec::new();
    for entry in fs::read_dir(folder).with_context(context)? {
        backups.extend(Backup::of(&entry.with_context(context)?.path()));
    }
    backups.sort_by_key(|one| Reverse(one.order()));
    Ok(backups)
}

/// Deletes the daily backups that are too old.
fn thin_out(folder: &Path) -> Result<()> {
    let backups = list(folder)?;
    let daily = backups.iter().filter(|one| one.kind == BackupKind::Daily);
    for old in daily.skip(DAILY) {
        fs::remove_file(&old.path)
            .with_context(|| format!("cannot delete {}", old.path.display()))?;
    }
    Ok(())
}

/// Copies the backups that another folder does not have yet.
pub fn mirror_backups(from: &Path, to: &Path) -> Result<()> {
    // It is not created: a drive that is not connected must be noticed.
    ensure!(to.is_dir(), "the folder {} is not there", to.display());
    let there = list(to)?;
    for backup in list(from)? {
        let Some(name) = backup.path.file_name() else {
            continue;
        };
        if there.iter().any(|one| one.path.file_name() == Some(name)) {
            continue;
        }
        let target = to.join(name);
        let partial = with_suffix(&target, &format!(".{}.part", process::id()));
        fs::copy(&backup.path, &partial)
            .with_context(|| format!("cannot write {}", partial.display()))?;
        fs::rename(&partial, &target)
            .with_context(|| format!("cannot write {}", target.display()))?;
    }
    thin_out(to)
}

impl Database {
    /// The database in a file, which does not have to be there yet.
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }

    /// The folder with its backups.
    pub fn folder(&self) -> PathBuf {
        self.file.with_file_name("backups")
    }

    /// Its backups, the newest first.
    pub fn backups(&self) -> Result<Vec<Backup>> {
        list(&self.folder())
    }

    /// Opens the database on a day, counted from 1970-01-01, and backs it up:
    /// before its format changes, and once a day. A damaged one is refused
    /// before either.
    pub fn open(&self, day: u32) -> Result<OpenedDatabase> {
        let context = || format!("cannot open the database {}", self.file.display());
        if self.file.exists() {
            let connection = Connection::open(&self.file)
                .context("SQLite cannot open it")
                .with_context(context)?;
            let format = examine(&connection).with_context(context)?;
            if format == 0 && !self.backups()?.is_empty() {
                // It had something in it before.
                let empty = StoreError::Damaged("it is empty".to_owned());
                return Err(empty).with_context(context);
            }
            if (1..LATEST).contains(&format) {
                self.copy(&connection, BackupKind::Format(format), day)
                    .context("cannot back up the database before its format changes")?;
            }
        }
        let store = Store::open(&self.file)?;
        let problem = self
            .copy(&store.connection, BackupKind::Daily, day)
            .and_then(|()| thin_out(&self.folder()))
            .context("there is no backup of today")
            .err();
        Ok(OpenedDatabase { store, problem })
    }

    /// Writes the backup of a day unless it is there.
    fn copy(&self, connection: &Connection, kind: BackupKind, day: u32) -> Result<()> {
        let folder = self.folder();
        let target = folder.join(name::file_name(kind, day).context("today is not known")?);
        if target.exists() {
            return Ok(());
        }
        fs::create_dir_all(&folder)
            .with_context(|| format!("cannot create {}", folder.display()))?;
        back_up(connection, &target)
    }

    /// Puts a backup in the place of the database, which must be closed. What
    /// it replaces is kept with the backups. If anything fails, the database
    /// stays as it was.
    pub fn restore(&self, backup: &Path, day: u32) -> Result<OpenedDatabase> {
        let context = || format!("cannot restore {}", backup.display());
        self.check_backup(backup).with_context(context)?;
        let new = with_suffix(&self.file, ".new");
        fs::create_dir_all(self.folder()).with_context(context)?;
        fs::copy(backup, &new).with_context(context)?;
        let kept = self.set_aside(day).with_context(context)?;
        if let Err(error) = fs::rename(&new, &self.file) {
            if let Some(kept) = &kept {
                self.take_back(kept);
            }
            return Err(error).with_context(context);
        }
        self.open(day)
    }

    /// Refuses a file that is no usable backup.
    fn check_backup(&self, backup: &Path) -> Result<()> {
        ensure!(backup.is_file(), "the file is not there");
        ensure!(backup != self.file, "this is the database itself");
        let connection = Connection::open_with_flags(backup, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .context("SQLite cannot open it")?;
        if examine(&connection)? == 0 {
            bail!("it is not a database of this app");
        }
        Ok(())
    }

    /// Moves the database to its backups, with the files that `SQLite` keeps
    /// next to it after a crash: it may need them.
    fn set_aside(&self, day: u32) -> Result<Option<PathBuf>> {
        if !self.file.exists() {
            return Ok(None);
        }
        let folder = self.folder();
        let kept = (1..)
            .map_while(|number| name::file_name(BackupKind::Replaced(number), day))
            .map(|name| folder.join(name))
            .find(|path| !path.exists())
            .context("today is not known")?;
        fs::rename(&self.file, &kept)
            .context("the database is in use; is the app open in another window?")?;
        for suffix in ["-journal", "-wal", "-shm"] {
            let beside = with_suffix(&self.file, suffix);
            if beside.exists()
                && let Err(error) = fs::rename(&beside, with_suffix(&kept, suffix))
            {
                self.take_back(&kept);
                return Err(error).with_context(|| format!("cannot move {}", beside.display()));
            }
        }
        Ok(Some(kept))
    }

    /// Undoes [`Self::set_aside`] as far as possible.
    fn take_back(&self, kept: &Path) {
        for suffix in ["", "-journal", "-wal", "-shm"] {
            fs::rename(with_suffix(kept, suffix), with_suffix(&self.file, suffix)).ok();
        }
    }
}

impl Store {
    /// The folder for second copies of the backups, if the user chose one.
    pub fn backup_folder(&self) -> Result<Option<PathBuf>> {
        let folder = self
            .setting(FOLDER)
            .context("cannot read the backup folder")?;
        Ok(folder.filter(|folder| !folder.is_empty()).map(Into::into))
    }

    /// Sets or forgets the folder for second copies.
    pub fn save_backup_folder(&self, folder: Option<&Path>) -> Result<()> {
        let text = folder.map_or(Some(""), Path::to_str);
        let text = text.context("the folder's name cannot be saved")?;
        self.save_setting(FOLDER, text)
            .context("cannot save the backup folder")
    }
}
