use std::env;

use super::*;

/// 2027-01-01.
const DAY: u32 = 20_819;

/// A folder that is gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Result<Self> {
        let path = env::temp_dir().join(format!("soda-backups-{name}-{}", process::id()));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    fn database(&self) -> Database {
        Database::new(self.0.join("soda.db"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

fn names(folder: &Path) -> Result<Vec<String>> {
    let backups = list(folder)?;
    let names = backups.iter().filter_map(|one| one.path.file_name());
    Ok(names
        .map(|name| name.to_string_lossy().into_owned())
        .collect())
}

fn query(path: &Path) -> Result<Option<String>> {
    Store::open(path)?.query()
}

/// Overwrites the middle of a database.
fn damage(path: &Path) -> Result<()> {
    let mut bytes = fs::read(path)?;
    let bad = bytes.iter_mut().skip(4096).take(60_000);
    bad.for_each(|byte| *byte = 0xA5);
    Ok(fs::write(path, bytes)?)
}

#[test]
fn test_open_backs_up_once_a_day() -> Result<()> {
    let folder = Folder::new("daily")?;
    let database = folder.database();
    let opened = database.open(DAY)?;
    assert!(opened.problem.is_none());
    opened.store.save_query("first")?;
    drop(opened);
    database.open(DAY)?;
    assert_eq!(names(&database.folder())?, ["soda-2027-01-01.db"]);
    database.open(DAY + 1)?;
    let backups = database.backups()?;
    let found = backups
        .iter()
        .map(|one| query(&one.path))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(found, [Some("first".to_owned()), None], "the newest first");
    Ok(())
}

#[test]
fn test_open_keeps_thirty_daily_backups() -> Result<()> {
    let folder = Folder::new("thirty")?;
    let database = folder.database();
    let backups = database.folder();
    fs::create_dir_all(&backups)?;
    for day in 0..32 {
        let name = name::file_name(BackupKind::Daily, DAY - 40 + day).context("a day")?;
        fs::write(backups.join(name), "")?;
    }
    let other = [
        "soda-2020-01-01-format-3.db",
        "soda-2020-01-01-replaced-1.db",
    ];
    for name in other {
        fs::write(backups.join(name), "")?;
    }
    fs::write(backups.join("soda-notes.db"), "mine")?;
    database.open(DAY)?;
    let found = names(&backups)?;
    assert_eq!(found.len(), DAILY + 2);
    assert_eq!(
        found.first().map(String::as_str),
        Some("soda-2027-01-01.db")
    );
    assert!(other.iter().all(|name| found.iter().any(|own| own == name)));
    assert!(backups.join("soda-notes.db").exists(), "not a backup");
    Ok(())
}

#[test]
fn test_open_backs_up_before_the_format_changes() -> Result<()> {
    let folder = Folder::new("format")?;
    let database = folder.database();
    let connection = Connection::open(folder.0.join("soda.db"))?;
    schema::build(&connection, 3)?;
    drop(connection);
    database.open(DAY)?;
    let names = names(&database.folder())?;
    assert_eq!(names, ["soda-2027-01-01-format-3.db", "soda-2027-01-01.db"]);
    let old = Connection::open(database.folder().join("soda-2027-01-01-format-3.db"))?;
    assert_eq!(schema::format(&old)?, 3, "as it was before");
    Ok(())
}

#[test]
fn test_open_refuses_a_damaged_database_without_a_backup() -> Result<()> {
    let folder = Folder::new("damaged")?;
    let database = folder.database();
    database.open(DAY)?;
    let file = folder.0.join("soda.db");
    damage(&file)?;
    let error = database.open(DAY + 1).err().context("it was opened")?;
    let damaged = matches!(error.downcast_ref(), Some(StoreError::Damaged(_)));
    assert!(damaged, "{error:#}");
    fs::write(
        &file,
        "no database, but long enough to have a header of its own",
    )?;
    let error = database.open(DAY + 1).err().context("it was opened")?;
    let damaged = matches!(error.downcast_ref(), Some(StoreError::Damaged(_)));
    assert!(damaged, "{error:#}");
    assert_eq!(names(&database.folder())?, ["soda-2027-01-01.db"]);
    Ok(())
}

#[test]
fn test_open_refuses_a_database_that_became_empty() -> Result<()> {
    let folder = Folder::new("empty")?;
    let file = folder.0.join("soda.db");
    // Nothing was ever in this one.
    fs::write(&file, "")?;
    let database = folder.database();
    database.open(DAY)?;
    fs::write(&file, "")?;
    let error = database.open(DAY).err().context("it was opened")?;
    let damaged = matches!(error.downcast_ref(), Some(StoreError::Damaged(_)));
    assert!(damaged, "{error:#}");
    Ok(())
}

#[test]
fn test_open_does_not_call_a_busy_database_damaged() -> Result<()> {
    let folder = Folder::new("busy")?;
    let database = folder.database();
    database.open(DAY)?;
    let other = Connection::open(folder.0.join("soda.db"))?;
    other.execute_batch("BEGIN EXCLUSIVE")?;
    let error = database.open(DAY).err().context("it was opened")?;
    assert!(error.downcast_ref::<StoreError>().is_none(), "{error:#}");
    other.execute_batch("ROLLBACK")?;
    database.open(DAY)?;
    Ok(())
}

#[test]
fn test_open_refuses_a_newer_database() -> Result<()> {
    let folder = Folder::new("newer")?;
    let connection = Connection::open(folder.0.join("soda.db"))?;
    connection.pragma_update(None, "user_version", 99)?;
    drop(connection);
    let error = folder.database().open(DAY).err().context("it was opened")?;
    assert_eq!(error.downcast_ref(), Some(&StoreError::Newer(99)));
    Ok(())
}

#[test]
fn test_open_goes_on_without_a_backup() -> Result<()> {
    let folder = Folder::new("no-backup")?;
    let database = folder.database();
    // A file is in the way.
    fs::write(database.folder(), "")?;
    let opened = database.open(DAY)?;
    assert!(opened.problem.is_some());
    opened.store.save_query("it works")
}

#[test]
fn test_restore_keeps_what_it_replaces() -> Result<()> {
    let folder = Folder::new("restore")?;
    let database = folder.database();
    database.open(DAY)?.store.save_query("old")?;
    database.open(DAY + 1)?.store.save_query("new")?;
    let newest = database.backups()?.into_iter().next().context("a backup")?;
    for number in 1..=2 {
        let opened = database.restore(&newest.path, DAY + 1)?;
        assert_eq!(opened.store.query()?.as_deref(), Some("old"));
        let kept = format!("soda-2027-01-02-replaced-{number}.db");
        assert!(database.folder().join(kept).exists());
    }
    let kept = database.folder().join("soda-2027-01-02-replaced-1.db");
    assert_eq!(query(&kept)?.as_deref(), Some("new"));
    // That can be restored as well.
    assert_eq!(
        database.restore(&kept, DAY + 1)?.store.query()?.as_deref(),
        Some("new")
    );
    Ok(())
}

#[test]
fn test_restore_replaces_a_damaged_database() -> Result<()> {
    let folder = Folder::new("repair")?;
    let database = folder.database();
    database.open(DAY)?.store.save_query("old")?;
    database.open(DAY + 1)?;
    let file = folder.0.join("soda.db");
    damage(&file)?;
    fs::write(folder.0.join("soda.db-journal"), "left over")?;
    let newest = database.backups()?.into_iter().next().context("a backup")?;
    let opened = database.restore(&newest.path, DAY + 1)?;
    assert_eq!(opened.store.query()?.as_deref(), Some("old"));
    let kept = database
        .folder()
        .join("soda-2027-01-02-replaced-1.db-journal");
    assert_eq!(fs::read_to_string(kept)?, "left over");
    Ok(())
}

#[test]
fn test_restore_refuses_other_files_and_changes_nothing() -> Result<()> {
    let folder = Folder::new("refuse")?;
    let database = folder.database();
    database.open(DAY)?.store.save_query("mine")?;
    let text = folder.0.join("letter.db");
    fs::write(
        &text,
        "a letter that is no database at all, whatever its name says",
    )?;
    let empty = folder.0.join("empty.db");
    fs::write(&empty, "")?;
    let own = folder.0.join("soda.db");
    for path in [&text, &empty, &own, &folder.0.join("gone.db")] {
        assert!(database.restore(path, DAY).is_err(), "{}", path.display());
    }
    assert_eq!(query(&own)?.as_deref(), Some("mine"));
    assert_eq!(names(&database.folder())?, ["soda-2027-01-01.db"]);
    Ok(())
}

#[test]
fn test_restore_leaves_a_database_in_use() -> Result<()> {
    let folder = Folder::new("in-use")?;
    let database = folder.database();
    let opened = database.open(DAY)?;
    opened.store.save_query("mine")?;
    let backup = database.backups()?.into_iter().next().context("a backup")?;
    let restored = database.restore(&backup.path, DAY);
    if cfg!(windows) {
        assert!(restored.is_err());
        assert_eq!(opened.store.query()?.as_deref(), Some("mine"));
    }
    Ok(())
}

#[test]
fn test_mirror_backups_catches_up() -> Result<()> {
    let folder = Folder::new("mirror")?;
    let database = folder.database();
    database.open(DAY)?;
    let second = folder.0.join("second");
    let error = mirror_backups(&database.folder(), &second).err();
    let error = error.context("the folder is missing")?.to_string();
    assert!(error.contains("second"), "{error}");
    fs::create_dir_all(&second)?;
    database.open(DAY + 1)?;
    mirror_backups(&database.folder(), &second)?;
    mirror_backups(&database.folder(), &second)?;
    assert_eq!(names(&second)?, names(&database.folder())?);
    assert_eq!(fs::read_dir(&second)?.count(), 2, "nothing else");
    Ok(())
}

#[test]
fn test_backup_folder_is_remembered_and_forgotten() -> Result<()> {
    let store = Store::in_memory()?;
    assert_eq!(store.backup_folder()?, None);
    store.save_backup_folder(Some(Path::new("drive/soda")))?;
    assert_eq!(store.backup_folder()?, Some(PathBuf::from("drive/soda")));
    store.save_backup_folder(None)?;
    assert_eq!(store.backup_folder()?, None);
    Ok(())
}
