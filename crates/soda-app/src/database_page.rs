//! The page with the database's backups. It is also what the app shows when
//! the database cannot be used: then nothing else could be saved.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use gpui_kit::{
    AppContext, Context, Div, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Sizable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div, px,
};
use soda_store::{Backup, BackupKind, Database, StoreError, mirror_backups};
use tracing::{error, info};

use crate::{app::SharedStore, text};

/// What the user wants from the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DatabaseEvent {
    /// Open it again.
    Retry,
    /// Put the backup in this file in its place.
    Restore(PathBuf),
    /// Go back to the app.
    Back,
}

/// Which file window is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Backup,
    Folder,
}

/// The page.
pub(crate) struct DatabasePage {
    /// None if the app's folder is not known.
    database: Option<Database>,
    /// The open database; none if it cannot be used.
    store: Option<SharedStore>,
    backups: Vec<Backup>,
    /// The backup that the user has to confirm.
    chosen: Option<PathBuf>,
    /// Why the database cannot be used.
    reason: Option<SharedString>,
    error: Option<SharedString>,
    note: Option<SharedString>,
}

impl EventEmitter<DatabaseEvent> for DatabasePage {}

/// What is wrong, and what is the best way out.
fn reason(error: &anyhow::Error) -> String {
    let advice = match error.downcast_ref() {
        Some(StoreError::Newer(_)) => {
            "Use the newer version of the app if you can. What you entered with it is missing in \
             an older backup."
        }
        Some(StoreError::Damaged(_)) => {
            "Restore the newest backup. What you entered since then has to be entered again."
        }
        _ => {
            "If the app is open in another window, close that one and try again. Otherwise restore \
             a backup."
        }
    };
    format!("{error:#}. {advice}")
}

/// Why a backup was made.
fn kind(kind: BackupKind) -> &'static str {
    match kind {
        BackupKind::Daily => "First start of the day",
        BackupKind::Format(_) => "Before a new version of the app changed it",
        BackupKind::Replaced(_) => "Replaced by a backup",
    }
}

/// A backup's day, such as "2 Jan 2027".
fn day(backup: &Backup) -> String {
    let (year, month, day) = backup.date;
    format!("{day} {} {year}", text::months(&[month]))
}

impl DatabasePage {
    /// The backups of a database that is open.
    pub(crate) fn new(database: Option<Database>, store: SharedStore) -> Self {
        Self::with(database, Some(store), None)
    }

    /// The page for a database that cannot be used.
    pub(crate) fn broken(database: Option<Database>, error: &anyhow::Error) -> Self {
        Self::with(database, None, Some(reason(error).into()))
    }

    fn with(
        database: Option<Database>,
        store: Option<SharedStore>,
        reason: Option<SharedString>,
    ) -> Self {
        let mut page = Self {
            database,
            store,
            backups: Vec::new(),
            chosen: None,
            reason,
            error: None,
            note: None,
        };
        let listed = page.database.as_ref().map(Database::backups);
        match listed {
            Some(Ok(backups)) => page.backups = backups,
            Some(Err(error)) => page.error = Some(format!("{error:#}").into()),
            None => {}
        }
        page
    }

    /// Shows how something went.
    pub(crate) fn report(&mut self, result: Result<SharedString>, cx: &mut Context<Self>) {
        (self.error, self.note) = match result {
            Ok(note) => (None, Some(note)),
            Err(error) => {
                error!(error = format!("{error:#}"), "the backup page failed");
                (Some(format!("{error:#}").into()), None)
            }
        };
        cx.notify();
    }

    fn choose(choice: Choice, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: choice == Choice::Backup,
            directories: choice == Choice::Folder,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let chosen = match answer.await {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(error.context("the file window failed")),
                // The window was closed.
                Err(_) => return,
            };
            this.update(cx, |this, cx| match (chosen, choice) {
                // The user changed their mind.
                (Ok(None), _) => {}
                (Ok(Some(path)), Choice::Backup) => {
                    this.chosen = Some(path);
                    cx.notify();
                }
                (Ok(Some(path)), Choice::Folder) => this.set_folder(Some(path), cx),
                (Err(error), _) => this.report(Err(error), cx),
            })
            .ok();
        })
        .detach();
    }

    fn set_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        let (Some(store), Some(database)) = (&self.store, &self.database) else {
            return;
        };
        let saved = store.borrow().save_backup_folder(folder.as_deref());
        if let Err(error) = saved {
            return self.report(Err(error), cx);
        }
        let Some(folder) = folder else {
            return self.report(Ok("Backups are only kept on this computer now.".into()), cx);
        };
        let from = database.folder();
        let copied = cx.background_spawn(async move { mirror_backups(&from, &folder) });
        cx.spawn(async move |this, cx| {
            let copied = copied.await.context("the backups could not be copied");
            let note = copied.map(|()| "The backups are in the second folder as well.".into());
            this.update(cx, |this, cx| this.report(note, cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn restore(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.chosen.take() {
            info!("restoring a backup");
            cx.emit(DatabaseEvent::Restore(path));
            cx.notify();
        }
    }

    /// Asks before anything is replaced.
    fn question(&self, path: &Path, cx: &Context<Self>) -> Div {
        let backup = self.backups.iter().find(|one| one.path == path);
        let name = backup.map_or_else(
            || format!("the backup {}", path.display()),
            |backup| format!("the backup of {}", day(backup)),
        );
        let after = if self.store.is_some() {
            "Everything entered since then is gone from the app. The current database is kept as a \
             backup."
        } else {
            "The database that cannot be used is kept as a backup."
        };
        v_flex()
            .gap_2()
            .p_3()
            .border_1()
            .border_color(cx.theme().warning)
            .rounded(cx.theme().radius)
            .child(format!("Restore {name}? {after}"))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("database-restore")
                            .primary()
                            .label("Restore it")
                            .on_click(cx.listener(|this, _, _, cx| this.restore(cx))),
                    )
                    .child(
                        Button::new("database-keep")
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.chosen = None;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn list(&self, cx: &Context<Self>) -> Div {
        let lines = self.backups.iter().enumerate().map(|(index, backup)| {
            let path = backup.path.clone();
            h_flex()
                .gap_3()
                .px_3()
                .py_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(div().w(px(120.)).flex_none().child(day(backup)))
                .child(
                    div()
                        .flex_1()
                        .text_color(cx.theme().muted_foreground)
                        .child(kind(backup.kind)),
                )
                .child(
                    Button::new(("database-backup", index))
                        .small()
                        .label("Restore…")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.chosen = Some(path.clone());
                            cx.notify();
                        })),
                )
        });
        v_flex()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius)
            .children(lines)
    }

    /// The second folder, which only an open database knows.
    fn second(&self, cx: &Context<Self>) -> Option<Div> {
        let store = self.store.as_ref()?;
        let folder = store.borrow().backup_folder();
        let (text, is_set) = match folder {
            Ok(Some(folder)) => (folder.display().to_string(), true),
            Ok(None) => (
                "None. Choose one on a network drive or in the cloud, so that a broken computer \
                 loses nothing."
                    .to_owned(),
                false,
            ),
            Err(error) => (format!("{error:#}"), false),
        };
        let remove = is_set.then(|| {
            Button::new("database-folder-remove")
                .ghost()
                .label("Remove")
                .on_click(cx.listener(|this, _, _, cx| this.set_folder(None, cx)))
        });
        Some(
            h_flex()
                .gap_3()
                .child(div().flex_none().child("Second folder"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(cx.theme().muted_foreground)
                        .child(text),
                )
                .child(
                    Button::new("database-folder")
                        .label("Choose folder…")
                        .on_click(cx.listener(|_, _, _, cx| Self::choose(Choice::Folder, cx))),
                )
                .children(remove),
        )
    }

    fn buttons(&self, cx: &Context<Self>) -> Div {
        let file = self.database.is_some().then(|| {
            Button::new("database-file")
                .label("Choose a backup file…")
                .on_click(cx.listener(|_, _, _, cx| Self::choose(Choice::Backup, cx)))
        });
        let row = h_flex().gap_2();
        if self.store.is_some() {
            let back = Button::new("database-back")
                .ghost()
                .label("Back")
                .on_click(cx.listener(|_, _, _, cx| cx.emit(DatabaseEvent::Back)));
            return row.child(back).child(div().flex_1()).children(file);
        }
        let retry = Button::new("database-retry")
            .primary()
            .label("Try again")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(DatabaseEvent::Retry)));
        let close = Button::new("database-close")
            .label("Close")
            .on_click(|_, _, cx| cx.quit());
        row.child(retry).children(file).child(close)
    }
}

impl Render for DatabasePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = |id: &'static str, alert: Alert| div().id(id).test_support().child(alert);
        let title = if self.reason.is_some() {
            "The database cannot be used"
        } else {
            "Backups"
        };
        let muted = cx.theme().muted_foreground;
        let about = if self.backups.is_empty() {
            "There are no backups yet."
        } else {
            "Backups of your decisions, tickets and new conditions. Workbooks are not in them."
        };
        v_flex()
            .id("database")
            .test_support()
            .size_full()
            .items_center()
            .overflow_y_scroll()
            .p_4()
            .child(
                v_flex()
                    .w(px(760.))
                    .gap_3()
                    .child(div().text_2xl().child(title))
                    .children(self.reason.clone().map(|reason| {
                        message("database-reason", Alert::error("database-why", reason))
                    }))
                    .children(self.error.clone().map(|error| {
                        message("database-error", Alert::error("database-error-text", error))
                    }))
                    .children(self.note.clone().map(|note| {
                        message("database-note", Alert::success("database-note-text", note))
                    }))
                    .child(self.buttons(cx))
                    .children(self.second(cx))
                    .children(self.chosen.as_deref().map(|path| self.question(path, cx)))
                    .child(div().text_color(muted).child(about))
                    .child(self.list(cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reason_names_the_way_out() {
        let text = |error: StoreError| reason(&anyhow::Error::new(error).context("cannot open"));
        assert!(text(StoreError::Newer(99)).contains("newer version of the app if"));
        assert!(text(StoreError::Damaged("page 3".to_owned())).contains("newest backup"));
        assert!(reason(&anyhow::anyhow!("locked")).contains("another window"));
    }
}
