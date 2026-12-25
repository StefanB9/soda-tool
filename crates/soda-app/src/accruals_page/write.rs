//! Writes the closing's file.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui_kit::{AppContext, Context, PathPromptOptions};
use tracing::info;

use super::{AccrualsPage, Message};
use crate::accruals::files::{accrual_bytes, write_accruals};

impl AccrualsPage {
    /// Builds the file, asks for a folder and writes it there.
    pub(super) fn write(&mut self, cx: &mut Context<Self>) {
        let accounts = self.store.borrow().accrual_accounts();
        let accounts = match accounts {
            Ok(accounts) => accounts,
            Err(error) => return self.fail(&error, cx),
        };
        let order = self.list(cx).order(accounts, self.today.day);
        // The file is remembered even if the page is closed meanwhile.
        let store = self.store.clone();
        self.writing = true;
        self.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let written: Result<Option<PathBuf>> = async {
                let (order, bytes) = cx
                    .background_spawn(async move {
                        let bytes = accrual_bytes(&order)?;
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
                let (path, file) = cx
                    .background_spawn(async move { write_accruals(&order, &bytes, &folder) })
                    .await?;
                if let Err(error) = store.borrow_mut().save_accrual_file(&file) {
                    // The next file would be compared with the wrong one. The
                    // error matters more than a file that stays.
                    std::fs::remove_file(&path).ok();
                    return Err(error);
                }
                info!(lines = file.lines.len(), "wrote the accruals");
                Ok(Some(path))
            }
            .await;
            this.update(cx, |this, cx| {
                this.writing = false;
                match written {
                    Ok(Some(path)) => {
                        this.message = Some(Message::Written(path));
                        this.saved(Ok(()), cx);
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
