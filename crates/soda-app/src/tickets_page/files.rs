//! Reads the page's files and writes the one for the colleagues.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui_kit::{AppContext, Context, PathPromptOptions};
use soda_core::{take_over, tickets_of};
use tracing::info;

use super::{Message, TicketsPage};
use crate::{
    files::file_name,
    text,
    tickets::files::{OverviewOrder, overview_bytes, read_export, read_tracking, write_overview},
};

/// What is being done with a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    /// Reading the export of the ticket system.
    Export,
    /// Taking over the tracking file.
    TakeOver,
    /// Reading the colleagues' checks.
    Checks,
    /// Writing the file for the colleagues.
    Write,
}

/// What a file holds.
enum Read {
    Export(Vec<soda_core::ExportedTicket>),
    Tracking(crate::tickets::files::Tracking),
}

impl TicketsPage {
    /// Lets the user choose a file and reads it.
    pub(super) fn choose(work: Work, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let read: Result<Option<(PathBuf, Read)>> = async {
                let chosen = answer.await?.context("the file window failed")?;
                let Some(path) = chosen.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                this.update(cx, |this, cx| {
                    this.working = Some(work);
                    this.message = None;
                    cx.notify();
                })?;
                let own = path.clone();
                let read = cx.background_spawn(async move {
                    if work == Work::Export {
                        read_export(&own).map(Read::Export)
                    } else {
                        read_tracking(&own).map(Read::Tracking)
                    }
                });
                Ok(Some((path, read.await?)))
            }
            .await;
            this.update(cx, |this, cx| {
                this.working = None;
                let note = read.and_then(|read| {
                    let Some((path, read)) = read else {
                        // The user changed their mind.
                        return Ok(None);
                    };
                    this.take(work, &file_name(&path), read, cx).map(Some)
                });
                match note {
                    Ok(Some(note)) => {
                        info!(?work, "read a file for the tickets");
                        this.message = Some(Message::Note(note.into()));
                    }
                    Ok(None) => {}
                    Err(error) => this.fail(&error, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Keeps what a file holds and says what changed.
    fn take(
        &mut self,
        work: Work,
        name: &str,
        read: Read,
        cx: &mut Context<Self>,
    ) -> Result<String> {
        self.keep_comment(cx);
        let before = self.list(cx).saved().tickets.len();
        let note = match read {
            Read::Export(tickets) => {
                self.store
                    .borrow_mut()
                    .save_ticket_export(name, self.today.day, &tickets)?;
                self.reload(cx)?;
                let new = self.list(cx).saved().tickets.len() - before;
                format!(
                    "Read {} from {name}. {} new here.",
                    text::count(tickets.len(), "ticket"),
                    if new == 0 {
                        "None is".to_owned()
                    } else {
                        format!(
                            "{} {}",
                            text::count(new, "ticket"),
                            if new == 1 { "is" } else { "are" }
                        )
                    }
                )
            }
            Read::Tracking(tracking) if work == Work::TakeOver => {
                let taken = take_over(&tracking.overviews);
                let names = tracking.overviews.iter().max_by_key(|own| &own.name);
                let names = names.map_or_else(Default::default, |own| own.checkers.clone());
                self.store
                    .borrow_mut()
                    .take_over_tickets(&taken, &names, &tracking.purchasers)?;
                self.reload(cx)?;
                let all = self.list(cx).saved().tickets.len();
                format!(
                    "Took over {} from {name}. With newer ones from the export there are {all}.",
                    text::count(taken.tickets.len(), "ticket"),
                )
            }
            Read::Tracking(tracking) => {
                let read = tickets_of(&tracking.overviews);
                let (changed, conflicts) = self.list(cx).read_checks(&read);
                let own = changed.iter().map(|(key, notes)| (key.as_str(), notes));
                self.store.borrow_mut().save_tickets(own)?;
                self.reload(cx)?;
                let different = conflicts.len();
                self.change_list(cx, |list| list.set_conflicts(conflicts));
                let note = format!(
                    "Read new checks of {} from {name}.",
                    text::count(changed.len(), "ticket")
                );
                if different == 0 {
                    note
                } else {
                    format!(
                        "{note} {} from what is known here; decide below.",
                        if different == 1 {
                            "1 check differs".to_owned()
                        } else {
                            format!("{different} checks differ")
                        }
                    )
                }
            }
        };
        Ok(note)
    }

    /// Shows what the database has, with the workbook's rows.
    fn reload(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let saved = self.store.borrow().tickets()?;
        self.change_list(cx, |list| list.set_saved(saved));
        self.remember_rows(cx)
    }

    /// Builds the colleagues' file, asks for a folder and writes it there.
    pub(super) fn write(&mut self, cx: &mut Context<Self>) {
        self.keep_comment(cx);
        let (list, today) = (self.list(cx), self.today);
        let saved = list.saved();
        let order = OverviewOrder {
            lines: list.overview(&self.entry_lists(cx), today.quarter),
            checkers: saved.checkers.clone(),
            quarter: today.quarter,
            exported: saved.export_file.as_ref().map(|(_, day)| *day),
        };
        self.working = Some(Work::Write);
        self.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let written: Result<Option<PathBuf>> = async {
                let bytes = cx.background_spawn(async move {
                    let bytes = overview_bytes(&order)?;
                    anyhow::Ok(bytes)
                });
                let bytes = bytes.await?;
                let answer = cx.update(|cx| {
                    cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some("Write the file here".into()),
                    })
                });
                let folder = answer.await?.context("the folder window failed")?;
                let Some(folder) = folder.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                let write = cx.background_spawn(async move {
                    write_overview(today.quarter, today.day, &bytes, &folder)
                });
                write.await.map(Some)
            }
            .await;
            this.update(cx, |this, cx| {
                this.working = None;
                match written {
                    Ok(Some(path)) => {
                        let text = format!(
                            "Written: {}. Your colleagues check there; read it back with \"Read \
                             checks\".",
                            path.display()
                        );
                        this.message = Some(Message::Note(text.into()));
                    }
                    Ok(None) => {}
                    Err(error) => this.fail(&error, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
