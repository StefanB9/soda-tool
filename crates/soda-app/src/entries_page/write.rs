//! Writes the file.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui_kit::{AppContext, Context, PathPromptOptions};
use tracing::info;

use super::{EntriesView, Message};
use crate::{
    entries::files::{EntryOrder, entry_bytes, write_entries},
    files::file_name,
};

impl EntriesView {
    /// Builds the file, asks for a folder and writes it there.
    pub(super) fn write(&mut self, cx: &mut Context<Self>) {
        let list = self.list(cx);
        let Ok(book) = list.book() else {
            return;
        };
        let order = EntryOrder {
            book: book.clone(),
            entries: list
                .ready()
                .into_iter()
                .map(|entry| (entry.id, entry.draft.clone()))
                .collect(),
            changes: list.changes(),
            signed: list.signed().to_vec(),
            dropped: list.dropped_ids().map(str::to_owned).collect(),
            day: self.today.day,
            invoiced: list.invoiced().cloned(),
        };
        // The file is remembered even if the page is closed meanwhile.
        let store = self.store.clone();
        self.writing = true;
        self.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let written: Result<Option<PathBuf>> = async {
                let (order, bytes) = cx
                    .background_spawn(async move {
                        let bytes = entry_bytes(&order)?;
                        anyhow::Ok((order, bytes))
                    })
                    .await?;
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
                let (year, day) = (order.book.year(), order.day);
                let path = cx
                    .background_spawn(async move { write_entries(year, day, &bytes, &folder) })
                    .await?;
                let entries = order.entries.iter().map(|(id, draft)| {
                    let invoiced = order.invoiced.as_ref();
                    (*id, order.book.written_cells(draft, day, invoiced))
                });
                let entries: Vec<_> = entries.collect();
                let saved = store
                    .borrow_mut()
                    .entries_written(&entries, &file_name(&path), day);
                if let Err(error) = saved {
                    // Its numbers would be given out again. The error matters
                    // more than a file that stays.
                    std::fs::remove_file(&path).ok();
                    return Err(error);
                }
                info!(rows = entries.len(), "wrote the new conditions");
                Ok(Some(path))
            }
            .await;
            this.update(cx, |this, cx| {
                this.writing = false;
                match written {
                    Ok(Some(path)) => {
                        this.saved(Ok(()), cx);
                        this.message = Some(Message::Written(path));
                    }
                    // The user changed their mind.
                    Ok(None) => cx.notify(),
                    Err(error) => this.fail(&error, cx),
                }
            })
            .ok();
        })
        .detach();
    }
}
