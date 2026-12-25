//! The files for accounting: older ones, their codes, and writing new ones.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use gpui_kit::{
    App, AppContext, Context, Div, Entity, InteractiveElement, ParentElement, PathPromptOptions,
    SharedString, StatefulInteractiveElement, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable,
        button::Button,
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputState},
        v_flex,
    },
    div,
};
use soda_core::{Reasons, ServiceCodes};
use soda_store::Output;
use tracing::info;

use super::{Message, OutputsPage, Work};
use crate::{
    files::file_name,
    outputs::{
        files::{prepare, write_all},
        past::load_past,
        words,
    },
    text,
};

/// Where the user types the codes of the service file.
pub(super) struct CodeInputs {
    percent: Entity<InputState>,
    fixed: Entity<InputState>,
    language: Entity<InputState>,
}

impl CodeInputs {
    pub(super) fn new(window: &mut Window, cx: &mut Context<OutputsPage>) -> Self {
        let mut input = || cx.new(|cx| InputState::new(window, cx));
        Self {
            percent: input(),
            fixed: input(),
            language: input(),
        }
    }

    pub(super) fn set(
        &self,
        codes: &ServiceCodes,
        window: &mut Window,
        cx: &mut Context<OutputsPage>,
    ) {
        for (input, code) in [
            (&self.percent, &codes.reasons.percent),
            (&self.fixed, &codes.reasons.fixed),
            (&self.language, &codes.language),
        ] {
            input.update(cx, |input, cx| input.set_value(code.clone(), window, cx));
        }
    }

    fn codes(&self, cx: &App) -> ServiceCodes {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        ServiceCodes {
            reasons: Reasons {
                percent: text(&self.percent),
                fixed: text(&self.fixed),
            },
            language: text(&self.language),
        }
    }
}

impl OutputsPage {
    /// The files, the oldest first.
    #[cfg(test)]
    pub(crate) fn files<'a>(&self, cx: &'a App) -> &'a [Output] {
        self.list(cx).files()
    }

    /// Says whether a file went to accounting.
    pub(crate) fn use_file(&mut self, id: i64, used: bool, cx: &mut Context<Self>) {
        let saved = self.store.borrow().use_output(id, used);
        self.message = None;
        self.files_changed(saved, cx);
    }

    /// Looks again what is open after the files changed.
    fn files_changed(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        let remembered = result.and_then(|()| {
            let store = self.store.borrow();
            Ok((store.outputs()?, store.corrections()?))
        });
        match remembered {
            Ok((files, corrections)) => {
                self.change_table(cx, |amounts| {
                    amounts.list.set_files(files);
                    amounts.list.set_corrections(corrections);
                    amounts.refresh();
                });
                self.refresh_corrections(cx);
            }
            Err(error) => self.fail(&error, cx),
        }
    }

    fn save_codes(&mut self, cx: &mut Context<Self>) {
        let saved = self
            .store
            .borrow()
            .save_service_codes(&self.codes.codes(cx));
        match saved {
            Ok(()) => {
                self.message = Some(Message::Note(
                    "The codes are saved on this computer.".into(),
                ));
                cx.notify();
            }
            Err(error) => self.fail(&error, cx),
        }
    }

    /// Lets the user choose files that went to accounting before.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        let day = self.today.day;
        self.working = Some(Work::Load);
        self.message = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let paths = match answer.await {
                Ok(paths) => paths.context("the file window failed"),
                Err(error) => Err(error.into()),
            };
            let past = match paths {
                Ok(paths) => {
                    let paths = paths.unwrap_or_default();
                    cx.background_spawn(async move { load_past(&paths, day) })
                        .await
                }
                Err(error) => Err(error),
            };
            this.update_in(cx, |this, window, cx| {
                this.working = None;
                let saved = past.and_then(|past| {
                    let mut store = this.store.borrow_mut();
                    past.save(&mut store)?;
                    Ok((past.len(), store.service_codes()?))
                });
                match saved {
                    // The user changed their mind.
                    Ok((0, _)) => cx.notify(),
                    Ok((count, codes)) => {
                        info!(count, "loaded older files");
                        this.codes.set(&codes, window, cx);
                        let text = format!("{} loaded.", text::count(count, "file"));
                        this.message = Some(Message::Note(text.into()));
                        this.files_changed(Ok(()), cx);
                    }
                    Err(error) => this.fail(&error, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Builds the files, asks for a folder and writes them there.
    pub(super) fn write(&mut self, cx: &mut Context<Self>) {
        let layouts = self.store.borrow().layouts();
        let known = layouts.and_then(|layouts| Ok((layouts, self.store.borrow().service_codes()?)));
        let (layouts, codes) = match known {
            Ok(known) => known,
            Err(error) => return self.fail(&error, cx),
        };
        let path = self.path.clone();
        let order = self.list(cx).order(path, layouts, codes, self.today.day);
        // The files count as invoiced even if the page is closed meanwhile.
        let store = self.store.clone();
        self.working = Some(Work::Write);
        self.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let written: Result<Option<(PathBuf, SharedString)>> = async {
                let prepared = cx.background_spawn(async move { prepare(&order) }).await?;
                let answer = cx.update(|cx| {
                    cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some("Write files here".into()),
                    })
                });
                let folder = answer.await?.context("the folder window failed")?;
                let Some(folder) = folder.and_then(|paths| paths.into_iter().next()) else {
                    return Ok(None);
                };
                let written = cx
                    .background_spawn(async move { write_all(&prepared, &folder) })
                    .await?;
                if let Err(error) = store.borrow_mut().save_outputs(&written.outputs) {
                    // They would be offered again although the files exist.
                    written.undo();
                    return Err(error);
                }
                info!(files = written.files.len(), "wrote files for accounting");
                let names: Vec<_> = written.files.iter().map(|path| file_name(path)).collect();
                let text = format!("Written: {}", names.join(", "));
                Ok(written
                    .files
                    .into_iter()
                    .next()
                    .map(|path| (path, text.into())))
            }
            .await;
            this.update(cx, |this, cx| {
                this.working = None;
                match written {
                    Ok(Some((path, text))) => {
                        this.message = Some(Message::Written(path, text));
                        this.files_changed(Ok(()), cx);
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

    pub(super) fn files_view(&self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let code = |id: &'static str, label: &'static str, input: &Entity<InputState>| {
            v_flex()
                .gap_1()
                .child(div().text_color(muted).child(label))
                .child(div().id(id).test_support().w_40().child(Input::new(input)))
        };
        let codes = h_flex()
            .gap_3()
            .items_end()
            .child(code(
                "outputs-percent",
                "Order reason for %",
                &self.codes.percent,
            ))
            .child(code(
                "outputs-fixed",
                "Order reason, fixed",
                &self.codes.fixed,
            ))
            .child(code("outputs-language", "Language", &self.codes.language))
            .child(
                Button::new("outputs-save-codes")
                    .label("Save codes")
                    .on_click(cx.listener(|this, _, _, cx| this.save_codes(cx))),
            );
        let load = h_flex()
            .gap_3()
            .child(
                Button::new("outputs-load")
                    .label("Load older files…")
                    .disabled(self.working == Some(Work::Write))
                    .loading(self.working == Some(Work::Load))
                    .on_click(cx.listener(|this, _, window, cx| this.load(window, cx))),
            )
            .child(div().flex_1().min_w_0().text_color(muted).child(
                "Load the price reduction and service files of this year once. The app learns \
                 their layout and what was invoiced.",
            ));
        let files = self.list(cx).files();
        let lines: Vec<_> = files.iter().rev().map(|file| line(file, cx)).collect();
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_4()
            .child(load)
            .child(codes)
            .child(
                v_flex()
                    .id("outputs-file-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_2()
                    .children(
                        lines
                            .is_empty()
                            .then(|| div().text_color(muted).child("No files yet")),
                    )
                    .children(lines),
            )
    }
}

fn line(output: &Output, cx: &Context<OutputsPage>) -> Div {
    let file = &output.file;
    let id = output.id;
    let about = format!(
        "{} · {} · {} · saved here on {}",
        words::kind(file.kind),
        text::quarter(file.quarter),
        text::count(file.lines.len(), "line"),
        text::day(file.day)
    );
    h_flex()
        .gap_4()
        .p_3()
        .border_1()
        .border_color(cx.theme().border)
        .rounded(cx.theme().radius)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(file.name.clone()))
                .child(div().text_color(cx.theme().muted_foreground).child(about)),
        )
        .child(
            Checkbox::new(SharedString::from(format!("outputs-used-{id}")))
                .label("Went to accounting")
                .checked(output.used)
                .on_change(cx.listener(move |this, used: &bool, _, cx| {
                    this.use_file(id, *used, cx);
                })),
        )
}
