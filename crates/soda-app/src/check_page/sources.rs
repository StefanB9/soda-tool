//! The choice of the source files, above the findings about them.

use std::path::PathBuf;

use anyhow::Result;
use gpui_kit::{
    App, AppContext, Context, EventEmitter, IntoElement, ParentElement, PathPromptOptions, Styled,
    component::{
        ActiveTheme,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use tracing::error;

use super::CheckPage;
use crate::{
    files::{self, Checked},
    findings::{FindingTab, words::data_name},
    sources::{SourceState, provided},
};

/// The workbook was checked again; [`CheckPage::take_rechecked`] has it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rechecked;

impl EventEmitter<Rechecked> for CheckPage {}

impl CheckPage {
    /// The new check, once.
    pub(crate) fn take_rechecked(&mut self) -> Option<Checked> {
        self.rechecked.take()
    }

    pub(super) fn shows_sources(&self, cx: &App) -> bool {
        !self.shows_changes && self.table.read(cx).delegate().tab() == FindingTab::Outdated
    }

    fn choose_sources(cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let chosen = match answer.await {
                Ok(Ok(paths)) => Ok(paths.unwrap_or_default()),
                Ok(Err(error)) => Err(error.context("the file window failed")),
                // The window was closed; nothing is left to report to.
                Err(_) => return,
            };
            this.update(cx, |this, cx| match chosen {
                // The user changed their mind.
                Ok(paths) if paths.is_empty() => {}
                Ok(paths) => this.take_sources(paths, cx),
                Err(error) => this.source_failed(&error, cx),
            })
            .ok();
        })
        .detach();
    }

    fn source_failed(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        error!(error = format!("{error:#}"), "the source files failed");
        self.checking = false;
        self.error = Some(format!("{error:#}").into());
        cx.notify();
    }

    /// Finds out what the files have, remembers them and checks again.
    fn take_sources(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.checking = true;
        self.error = None;
        cx.notify();
        let found = cx.background_spawn(async move {
            paths
                .into_iter()
                .map(|path| Ok((provided(&path)?, path)))
                .collect::<Result<Vec<_>>>()
        });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this, cx| {
                match found.and_then(|found| {
                    let store = this.store.borrow();
                    for (sheets, path) in found {
                        for sheet in sheets {
                            store.save_source(sheet, &path)?;
                        }
                    }
                    store.sources()
                }) {
                    Ok(sources) => {
                        let path = this.path.clone();
                        let checked =
                            cx.background_spawn(async move { files::check(path, &sources) });
                        Self::wait_for(checked, cx);
                    }
                    Err(error) => this.source_failed(&error, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn wait_for(checked: impl Future<Output = Result<Checked>> + 'static, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let checked = checked.await;
            this.update(cx, |this, cx| match checked {
                Ok(checked) => {
                    this.rechecked = Some(checked);
                    cx.emit(Rechecked);
                }
                Err(error) => this.source_failed(&error, cx),
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn source_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let named = |wanted: &SourceState| {
            let names: Vec<_> = self
                .sources
                .iter()
                .filter(|line| line.state == *wanted)
                .map(|line| data_name(line.data))
                .collect();
            names.join(", ")
        };
        let compared = named(&SourceState::Compared);
        let not_chosen = named(&SourceState::NotChosen);
        let failed = self.sources.iter().filter_map(|line| match &line.state {
            SourceState::Failed(why) => Some(
                div()
                    .text_color(cx.theme().warning)
                    .child(format!("Not checked: {}: {why}", data_name(line.data))),
            ),
            SourceState::Compared | SourceState::NotChosen => None,
        });
        let failed: Vec<_> = failed.collect();
        let muted = cx.theme().muted_foreground;
        let choose = Button::new("sources-choose")
            .label("Choose source files…")
            .when(compared.is_empty(), ButtonVariants::primary)
            .loading(self.checking)
            .on_click(cx.listener(|_, _, _, cx| Self::choose_sources(cx)));
        h_flex()
            .gap_4()
            .items_start()
            .child(div().flex_none().child(choose))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .text_color(muted)
                    .when(!compared.is_empty(), |lines| {
                        lines.child(format!("Compared: {compared}"))
                    })
                    .children(failed)
                    .when(!not_chosen.is_empty(), |lines| {
                        lines.child(format!("Not checked, no file chosen: {not_chosen}"))
                    }),
            )
    }
}
