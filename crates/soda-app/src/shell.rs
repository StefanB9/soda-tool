//! What the window holds: the app, or the page with the backups.

#[cfg(test)]
mod tests;

use std::{path::Path, rc::Rc};

use anyhow::{Context as _, Result};
use gpui_kit::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription, Window,
    component::ActiveTheme, div,
};
use soda_store::{Database, OpenedDatabase, mirror_backups};
use tracing::{error, warn};

use crate::{
    app::{Soda, Today},
    database_page::{DatabaseEvent, DatabasePage},
    open::ShowBackups,
};

/// What the user reads after the app was interrupted.
const INTERRUPTED: &str = "The app was not closed properly the last time, for example because the \
                           computer was switched off. What you saved is still there.";

/// The window's content.
pub(crate) struct Shell {
    /// None if the app's folder is not known.
    database: Option<Database>,
    today: Today,
    /// None while the database cannot be used.
    soda: Option<(Entity<Soda>, Subscription)>,
    /// Shown in place of the app.
    page: Option<(Entity<DatabasePage>, Subscription)>,
}

impl Shell {
    /// Opens the database and shows the app, or why that is not possible.
    /// `interrupted` says that the app did not come to its end the last time.
    pub(crate) fn new(
        database: Option<Database>,
        today: Today,
        interrupted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut shell = Self {
            database,
            today,
            soda: None,
            page: None,
        };
        shell.open(window, cx);
        if let Some((soda, _)) = shell.soda.as_ref().filter(|_| interrupted) {
            let open = soda.read(cx).open_screen().clone();
            open.update(cx, |open, cx| open.warn(INTERRUPTED.into(), cx));
        }
        shell
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self
            .database
            .as_ref()
            .context("the local application data folder is unknown")
            .and_then(|database| database.open(self.today.day));
        match opened {
            Ok(opened) => self.show_app(opened, window, cx),
            Err(error) => {
                error!(error = format!("{error:#}"), "no database");
                self.soda = None;
                let page = DatabasePage::broken(self.database.clone(), &error);
                self.show_page(page, window, cx);
            }
        }
    }

    fn show_app(&mut self, opened: OpenedDatabase, window: &mut Window, cx: &mut Context<Self>) {
        let problem = opened.problem.map(|error| {
            warn!(error = format!("{error:#}"), "no backup");
            format!("{error:#}").into()
        });
        let folder = opened.store.backup_folder();
        let soda = cx.new(|cx| Soda::new(opened.store, self.today, problem, window, cx));
        let open = soda.read(cx).open_screen().clone();
        let shown = cx.subscribe_in(&open, window, |this, _, _: &ShowBackups, window, cx| {
            if let Some((soda, _)) = &this.soda {
                let store = Rc::clone(soda.read(cx).store());
                let page = DatabasePage::new(this.database.clone(), store);
                this.show_page(page, window, cx);
            }
        });
        self.soda = Some((soda, shown));
        self.page = None;
        cx.notify();
        let Some(from) = self.database.as_ref().map(Database::folder) else {
            return;
        };
        // A network drive can take its time.
        let copied = cx.background_spawn(async move {
            match folder? {
                Some(to) => mirror_backups(&from, &to),
                None => Ok(()),
            }
        });
        cx.spawn(async move |_, cx| {
            if let Err(error) = copied.await {
                warn!(error = format!("{error:#}"), "no second backup");
                let text = format!("The backups are only on this computer: {error:#}");
                open.update(cx, |open, cx| open.warn(text.into(), cx));
            }
        })
        .detach();
    }

    fn show_page(&mut self, page: DatabasePage, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.new(|_| page);
        let asked = cx.subscribe_in(&page, window, |this, _, event, window, cx| match event {
            DatabaseEvent::Retry => this.open(window, cx),
            DatabaseEvent::Restore(path) => this.restore(path, window, cx),
            DatabaseEvent::Back => {
                this.page = None;
                cx.notify();
            }
        });
        self.page = Some((page, asked));
        cx.notify();
    }

    fn restore(&mut self, backup: &Path, window: &mut Window, cx: &mut Context<Self>) {
        match self.restored(backup, cx) {
            Ok(opened) => {
                self.show_app(opened, window, cx);
                if let Some((soda, _)) = &self.soda {
                    let open = soda.read(cx).open_screen().clone();
                    open.update(cx, |open, cx| {
                        open.report(Ok("The backup is restored.".into()), cx);
                    });
                }
            }
            Err(error) => {
                // The database is as it was before.
                let was_open = self.soda.is_some();
                if was_open {
                    self.open(window, cx);
                    if let Some((soda, _)) = &self.soda {
                        let store = Rc::clone(soda.read(cx).store());
                        let page = DatabasePage::new(self.database.clone(), store);
                        self.show_page(page, window, cx);
                    }
                }
                if let Some((page, _)) = &self.page {
                    page.update(cx, |page, cx| page.report(Err(error), cx));
                }
            }
        }
    }

    /// Closes the database and puts a backup in its place.
    fn restored(&self, backup: &Path, cx: &Context<Self>) -> Result<OpenedDatabase> {
        let database = self.database.as_ref().context("there is no database")?;
        if let Some((soda, _)) = &self.soda {
            soda.read(cx).close_store()?;
        }
        database.restore(backup, self.today.day)
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page.as_ref().map(|(page, _)| page.clone());
        let app = self.soda.as_ref().filter(|_| page.is_none());
        div()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .children(page)
            .children(app.map(|(soda, _)| soda.clone()))
    }
}
