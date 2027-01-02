use std::{fs, path::PathBuf};

use anyhow::{Context as _, Result, bail};
use gpui_kit::{
    AnyWindowHandle, ElementId, TestAppContext, base::Root, px, size, test::TestWindowExt,
};
use soda_core::Quarter;

use super::*;
use crate::book::test_support::TempDir;

/// 2027-01-01.
const DAY: u32 = 20_819;

/// The window of the app with a database of its own.
struct Harness<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
}

impl<'a> Harness<'a> {
    fn new(file: impl Into<Option<PathBuf>>, day: u32, cx: &'a mut TestAppContext) -> Result<Self> {
        Self::started(file, day, false, cx)
    }

    fn started(
        file: impl Into<Option<PathBuf>>,
        day: u32,
        interrupted: bool,
        cx: &'a mut TestAppContext,
    ) -> Result<Self> {
        let database = file.into().map(Database::new);
        cx.update(gpui_kit::init);
        let today = Today {
            day,
            quarter: Quarter::of_day(day).context("a day")?,
        };
        let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
            let shell = cx.new(|cx| Shell::new(database, today, interrupted, window, cx));
            Root::new(shell, window, cx)
        });
        let window = window.into();
        cx.run_until_parked();
        Ok(Self { cx, window })
    }

    fn shows(&mut self, id: impl Into<ElementId>) -> Result<bool> {
        self.cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
    }

    fn click(&mut self, id: impl Into<ElementId>) -> Result<()> {
        let id = id.into();
        if !self.shows(id.clone())? {
            bail!("{id} is not shown");
        }
        self.cx
            .update_window(self.window, |_, window, cx| window.click(id, cx))?;
        self.cx.run_until_parked();
        Ok(())
    }
}

fn a_damaged_database_only_shows_the_backups(cx: &mut TestAppContext) -> Result<()> {
    let dir = TempDir::new("shell-damaged")?;
    let file = dir.path().join("soda.db");
    Database::new(file.clone())
        .open(DAY)?
        .store
        .save_query("where day >= '2026-01-01'")?;
    Database::new(file.clone()).open(DAY + 1)?;
    fs::write(&file, "this is not what a database looks like")?;
    let mut app = Harness::new(file.clone(), DAY + 1, cx)?;
    assert!(app.shows("database-reason")?);
    assert!(!app.shows("open-workbook")?, "nothing else can be used");
    assert!(!app.shows("database-back")?);
    app.click("database-retry")?;
    assert!(app.shows("database-reason")?, "still damaged");
    app.click(("database-backup", 0_usize))?;
    app.click("database-keep")?;
    assert!(!app.shows("database-restore")?, "the user said no");
    app.click(("database-backup", 0_usize))?;
    app.click("database-restore")?;
    assert!(app.shows("open-workbook")?);
    assert!(app.shows("open-note")?);
    assert!(app.shows("open-copy-2027")?, "the query is back");
    Ok(())
}

fn a_backup_is_restored_while_the_app_runs(cx: &mut TestAppContext) -> Result<()> {
    let dir = TempDir::new("shell-restore")?;
    let file = dir.path().join("soda.db");
    let database = Database::new(file.clone());
    database.open(DAY)?;
    database
        .open(DAY)?
        .store
        .save_query("where day >= '2026-01-01'")?;
    let mut app = Harness::new(file, DAY, cx)?;
    assert!(app.shows("open-copy-2027")?);
    app.click("open-backups")?;
    assert!(!app.shows("open-workbook")?);
    app.click("database-back")?;
    app.click("open-backups")?;
    app.click(("database-backup", 0_usize))?;
    app.click("database-restore")?;
    assert!(app.shows("open-note")?);
    assert!(!app.shows("open-copy-2027")?, "there was no query yet");
    // The one it replaced is the newest now.
    app.click("open-backups")?;
    app.click(("database-backup", 0_usize))?;
    app.click("database-restore")?;
    assert!(app.shows("open-copy-2027")?);
    Ok(())
}

fn an_interrupted_app_says_so(cx: &mut TestAppContext) -> Result<()> {
    let dir = TempDir::new("shell-interrupted")?;
    let file = dir.path().join("soda.db");
    let mut app = Harness::started(file, DAY, true, cx)?;
    assert!(app.shows("open-warning")?);
    assert!(app.shows("open-workbook")?);
    Ok(())
}

#[gpui_kit::test]
fn test_an_interrupted_app_says_so(cx: &mut TestAppContext) {
    let result = an_interrupted_app_says_so(cx);
    assert!(result.is_ok(), "{result:?}");
}

fn a_bad_file_leaves_the_database(cx: &mut TestAppContext) -> Result<()> {
    let dir = TempDir::new("shell-bad-file")?;
    let file = dir.path().join("soda.db");
    Database::new(file.clone())
        .open(DAY)?
        .store
        .save_query("where day >= '2026-01-01'")?;
    let letter = dir.file(
        "letter.db",
        b"a letter, not a database, and long enough to see it",
    )?;
    let mut app = Harness::new(file, DAY, cx)?;
    app.click("open-backups")?;
    app.click("database-file")?;
    app.cx.simulate_path_prompt_response(|_| Some(vec![letter]));
    app.cx.run_until_parked();
    app.click("database-restore")?;
    assert!(app.shows("database-error")?);
    app.click("database-back")?;
    assert!(app.shows("open-copy-2027")?, "nothing was lost");
    Ok(())
}

fn a_second_folder_gets_copies(cx: &mut TestAppContext) -> Result<()> {
    let dir = TempDir::new("shell-second")?;
    let file = dir.path().join("soda.db");
    let second = dir.path().join("second");
    fs::create_dir_all(&second)?;
    {
        let mut app = Harness::new(file.clone(), DAY, cx)?;
        app.click("open-backups")?;
        app.click("database-folder")?;
        let chosen = second.clone();
        app.cx.simulate_path_prompt_response(|_| Some(vec![chosen]));
        app.cx.run_until_parked();
        assert!(app.shows("database-note")?);
        assert!(second.join("soda-2027-01-01.db").exists());
        app.click("database-back")?;
        assert!(!app.shows("open-warning")?);
    }
    fs::remove_dir_all(&second)?;
    let mut app = Harness::new(file, DAY + 1, cx)?;
    assert!(app.shows("open-warning")?, "the drive is not connected");
    assert!(app.shows("open-workbook")?, "the app can be used");
    app.click("open-backups")?;
    app.click("database-folder-remove")?;
    assert!(!app.shows("database-folder-remove")?);
    Ok(())
}

fn an_unknown_folder_says_so(cx: &mut TestAppContext) -> Result<()> {
    let mut app = Harness::new(None, DAY, cx)?;
    assert!(app.shows("database-reason")?);
    assert!(app.shows("database-close")?);
    assert!(!app.shows("database-file")?, "there is no place for it");
    Ok(())
}

/// GPUI ignores what a test returns.
fn check(result: &Result<()>) {
    assert!(result.is_ok(), "{result:?}");
}

#[gpui_kit::test]
fn test_a_damaged_database_only_shows_the_backups(cx: &mut TestAppContext) {
    check(&a_damaged_database_only_shows_the_backups(cx));
}

#[gpui_kit::test]
fn test_a_backup_is_restored_while_the_app_runs(cx: &mut TestAppContext) {
    check(&a_backup_is_restored_while_the_app_runs(cx));
}

#[gpui_kit::test]
fn test_a_bad_file_leaves_the_database(cx: &mut TestAppContext) {
    check(&a_bad_file_leaves_the_database(cx));
}

#[gpui_kit::test]
fn test_a_second_folder_gets_copies(cx: &mut TestAppContext) {
    check(&a_second_folder_gets_copies(cx));
}

#[gpui_kit::test]
fn test_an_unknown_folder_says_so(cx: &mut TestAppContext) {
    check(&an_unknown_folder_says_so(cx));
}
