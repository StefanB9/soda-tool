//! The first screen: the query and the two files.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use gpui_kit::{
    AppContext, ClipboardItem, Context, Div, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, PathPromptOptions, Render, SharedString, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};
use soda_core::{Quarter, for_year};
use tracing::{error, info};

use crate::{
    app::SharedStore,
    files::{self, Loaded},
};

/// Both files were read; [`OpenScreen::take_loaded`] has them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Opened;

/// Which file is being chosen.
#[derive(Debug, Clone, Copy)]
enum Choice {
    Workbook,
    Result,
}

/// The first screen.
pub(crate) struct OpenScreen {
    store: SharedStore,
    /// The years the query can be copied for, the likelier one first.
    years: Vec<u16>,
    workbook: Option<PathBuf>,
    result: Option<PathBuf>,
    loading: bool,
    loaded: Option<Loaded>,
    /// What went wrong last.
    error: Option<SharedString>,
    /// What went well last.
    note: Option<SharedString>,
}

impl EventEmitter<Opened> for OpenScreen {}

impl OpenScreen {
    /// A screen with nothing chosen yet.
    pub(crate) fn new(store: SharedStore, today: Quarter, error: Option<SharedString>) -> Self {
        let year = today.year();
        // In the first quarter the last one of the year before is filled in.
        let years = if today.number() == 1 {
            vec![year - 1, year]
        } else {
            vec![year]
        };
        Self {
            store,
            years,
            workbook: None,
            result: None,
            loading: false,
            loaded: None,
            error,
            note: None,
        }
    }

    /// The files that were read, once.
    pub(crate) fn take_loaded(&mut self) -> Option<Loaded> {
        self.loaded.take()
    }

    /// Shows how something went: a note, or the error.
    fn report(&mut self, result: Result<SharedString>, cx: &mut Context<Self>) {
        self.error = None;
        self.note = None;
        match result {
            Ok(note) => self.note = Some(note),
            Err(error) => {
                error!(error = format!("{error:#}"), "the open screen failed");
                self.error = Some(format!("{error:#}").into());
            }
        }
        cx.notify();
    }

    fn paste_query(&mut self, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        let result = text
            .context("The clipboard has no text. Copy the query first.")
            .and_then(|text| {
                for_year(&text, 2000).context(
                    "The text on the clipboard has no date such as '2026-01-01', so it is not the \
                     query.",
                )?;
                self.store.borrow().save_query(&text)
            })
            .map(|()| "The query is saved on this computer.".into());
        self.report(result, cx);
    }

    fn copy_query(&mut self, year: u16, cx: &mut Context<Self>) {
        let query = self.store.borrow().query();
        let result = query
            .and_then(|query| {
                query
                    .and_then(|query| for_year(&query, year))
                    .context("There is no saved query.")
            })
            .map(|query| {
                cx.write_to_clipboard(ClipboardItem::new_string(query));
                format!("The query for {year} is on the clipboard.").into()
            });
        self.report(result, cx);
    }

    fn choose(choice: Choice, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let chosen = match answer.await {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(error.context("the file window failed")),
                // The window was closed; nothing is left to report to.
                Err(_) => return,
            };
            this.update(cx, |this, cx| match chosen {
                Ok(None) => {}
                Ok(Some(path)) => {
                    match choice {
                        Choice::Workbook => this.workbook = Some(path),
                        Choice::Result => this.result = Some(path),
                    }
                    this.error = None;
                    cx.notify();
                }
                Err(error) => this.report(Err(error), cx),
            })
            .ok();
        })
        .detach();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let (Some(workbook), Some(result)) = (self.workbook.clone(), self.result.clone()) else {
            return;
        };
        let saved = self.store.borrow().decisions();
        let saved = match saved {
            Ok(saved) => saved,
            Err(error) => return self.report(Err(error), cx),
        };
        self.loading = true;
        self.error = None;
        self.note = None;
        cx.notify();
        let read = cx.background_spawn(async move { files::load(&workbook, &result, &saved) });
        cx.spawn(async move |this, cx| {
            let loaded = read.await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match loaded {
                    Ok(loaded) => {
                        info!(rows = loaded.session.rows().len(), "opened the files");
                        this.loaded = Some(loaded);
                        cx.emit(Opened);
                        cx.notify();
                    }
                    Err(error) => this.report(Err(error), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn query_step(&self, cx: &mut Context<Self>) -> Div {
        // A broken database shows its error once it is used.
        let has_query = matches!(self.store.borrow().query(), Ok(Some(_)));
        let text = if has_query {
            "Copy it, run it and save the result as a CSV file."
        } else {
            "Copy your query to the clipboard once. The app keeps it on this computer and sets the \
             year for you."
        };
        let copy = self
            .years
            .iter()
            .filter(|_| has_query)
            .enumerate()
            .map(|(index, &year)| {
                Button::new(SharedString::from(format!("open-copy-{year}")))
                    .label(format!("Copy query for {year}"))
                    .when(index == 0, ButtonVariants::primary)
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_query(year, cx)))
            })
            .collect::<Vec<_>>();
        let paste = Button::new("open-paste")
            .label(if has_query {
                "Replace with clipboard"
            } else {
                "Paste query from clipboard"
            })
            .on_click(cx.listener(|this, _, _, cx| this.paste_query(cx)));
        step(
            "1",
            "Query",
            text,
            h_flex().gap_2().children(copy).child(paste),
            cx,
        )
    }

    fn file_step(&self, choice: Choice, cx: &mut Context<Self>) -> Div {
        let (number, title, text, id, path) = match choice {
            Choice::Result => (
                "2",
                "Query result",
                "The CSV file with the result.",
                "open-result",
                &self.result,
            ),
            Choice::Workbook => (
                "3",
                "Workbook copy",
                "A copy of the master file. It stays unchanged: you get a new, filled copy.",
                "open-workbook",
                &self.workbook,
            ),
        };
        let name = path
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned());
        let color = if name.is_some() {
            cx.theme().foreground
        } else {
            cx.theme().muted_foreground
        };
        let action = h_flex()
            .gap_3()
            .child(
                Button::new(id)
                    .label("Choose file…")
                    .on_click(cx.listener(move |_, _, _, cx| Self::choose(choice, cx))),
            )
            .child(
                div()
                    .text_color(color)
                    .child(name.unwrap_or_else(|| "No file chosen".to_owned())),
            );
        step(number, title, text, action, cx)
    }
}

/// One numbered step.
fn step(
    number: &'static str,
    title: &'static str,
    text: &'static str,
    action: impl IntoElement,
    cx: &Context<OpenScreen>,
) -> Div {
    let theme = cx.theme();
    h_flex()
        .items_start()
        .gap_4()
        .p_4()
        .border_1()
        .border_color(theme.border)
        .rounded(theme.radius_lg)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size_7()
                .rounded_full()
                .bg(theme.secondary)
                .text_color(theme.secondary_foreground)
                .child(number),
        )
        .child(
            v_flex()
                .flex_1()
                // Lets long texts wrap inside the frame.
                .min_w_0()
                .gap_2()
                .child(div().text_base().child(title))
                .child(div().text_color(theme.muted_foreground).child(text))
                .child(action),
        )
}

impl Render for OpenScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.workbook.is_some() && self.result.is_some();
        let message = |id: &'static str, alert: Alert| div().id(id).test_support().child(alert);
        let review = Button::new("open-review")
            .primary()
            .label("Review figures")
            .disabled(!ready)
            .loading(self.loading)
            .on_click(cx.listener(|this, _, _, cx| this.load(cx)));
        v_flex().size_full().items_center().justify_center().child(
            v_flex()
                .w(px(640.))
                .gap_4()
                .child(div().text_2xl().child("Autoshipment figures"))
                .child(self.query_step(cx))
                .child(self.file_step(Choice::Result, cx))
                .child(self.file_step(Choice::Workbook, cx))
                .children(
                    self.error
                        .clone()
                        .map(|error| message("open-error", Alert::error("open-error-text", error))),
                )
                .children(
                    self.note
                        .clone()
                        .map(|note| message("open-note", Alert::success("open-note-text", note))),
                )
                .child(h_flex().justify_end().child(review)),
        )
    }
}
