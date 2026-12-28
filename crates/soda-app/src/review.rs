//! The review: a page for the autoshipment rows, one for the suppliers'
//! reports, and saving the filled copy.

mod autoship;
mod reports;

use std::{path::PathBuf, sync::Arc};

use anyhow::{Context as _, Result};
use gpui_kit::{
    App, AppContext, Context, Div, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable, Sizable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{NewFigure, Quarter};
use tracing::{error, info};

pub(crate) use self::{autoship::AutoshipPage, reports::ReportsPage};
use crate::{
    app::{SharedStore, Today},
    book::Book,
    files::{self, Loaded},
    session::Tab,
    text,
};

/// The user wants to choose other files.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Closed;

/// A page could not save what the user decided.
#[derive(Debug, Clone)]
pub(crate) struct NotSaved(Arc<anyhow::Error>);

/// The page being shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Autoship,
    Reports,
}

/// How the last action went.
enum Message {
    Saved { path: PathBuf, text: SharedString },
    Error(SharedString),
}

/// The review.
pub(crate) struct Review {
    path: PathBuf,
    book: Arc<Book>,
    /// The quarter of the day the app was started.
    today: Quarter,
    quarters: Vec<Quarter>,
    quarter: Quarter,
    page: Page,
    autoship: Option<Entity<AutoshipPage>>,
    reports: Option<Entity<ReportsPage>>,
    saving: bool,
    message: Option<Message>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Closed> for Review {}

impl Review {
    /// A review of the files that were read.
    pub(crate) fn new(
        loaded: Loaded,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let autoship = loaded
            .session
            .map(|session| cx.new(|cx| AutoshipPage::new(session, store.clone(), window, cx)));
        let reports = loaded.reports.map(|review| {
            cx.new(|cx| ReportsPage::new(review, store.clone(), today.day, window, cx))
        });
        let noted = reports.as_ref().map(|page| page.read(cx).note_arrivals(cx));
        let noted = noted.and_then(Result::err).map(|error| {
            error!(error = format!("{error:#}"), "the arrivals were not saved");
            Message::Error(format!("{error:#}").into())
        });
        let mut subscriptions = Vec::new();
        // A tick on a page changes the number of cells in the footer.
        if let Some(page) = &autoship {
            subscriptions.push(cx.observe(page, |_, _, cx| cx.notify()));
            subscriptions.push(cx.subscribe(page, |this, _, event: &NotSaved, cx| {
                this.fail(&event.0, cx);
            }));
        }
        if let Some(page) = &reports {
            subscriptions.push(cx.observe(page, |_, _, cx| cx.notify()));
            subscriptions.push(cx.subscribe(page, |this, _, event: &NotSaved, cx| {
                this.fail(&event.0, cx);
            }));
        }
        Self {
            path: loaded.path,
            book: Arc::new(loaded.book),
            today: today.quarter,
            quarter: loaded.quarter,
            quarters: loaded.quarters,
            page: if autoship.is_some() {
                Page::Autoship
            } else {
                Page::Reports
            },
            autoship,
            reports,
            saving: false,
            message: noted,
            _subscriptions: subscriptions,
        }
    }

    /// The page with the autoshipment rows, if there is a query result.
    #[cfg(test)]
    pub(crate) fn autoship(&self) -> Option<&Entity<AutoshipPage>> {
        self.autoship.as_ref()
    }

    /// The page with the reports, if there are any.
    #[cfg(test)]
    pub(crate) fn reports(&self) -> Option<&Entity<ReportsPage>> {
        self.reports.as_ref()
    }

    /// The figures to write from both pages, by row and column.
    fn figures(&self, cx: &App) -> Vec<(u32, u32, NewFigure)> {
        let column = self.book.quarter_column(self.quarter);
        let autoship = self
            .autoship
            .iter()
            .flat_map(|page| page.read(cx).session(cx).figures())
            .map(|(row, figure)| (row, column, figure));
        let reports = self
            .reports
            .iter()
            .flat_map(|page| page.read(cx).review(cx).figures());
        autoship.chain(reports).collect()
    }

    fn missing_rates(&self, cx: &App) -> Vec<u8> {
        self.autoship
            .as_ref()
            .map_or_else(Vec::new, |page| page.read(cx).session(cx).missing_rates())
    }

    fn set_quarter(&mut self, quarter: Quarter, cx: &mut Context<Self>) {
        self.message = None;
        self.quarter = quarter;
        if let Some(page) = &self.autoship {
            page.update(cx, |page, cx| page.set_quarter(quarter, cx));
        }
        if let Some(page) = &self.reports {
            page.update(cx, |page, cx| page.set_quarter(quarter, cx));
        }
        cx.notify();
    }

    fn fail(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        error!(error = format!("{error:#}"), "the review failed");
        self.message = Some(Message::Error(format!("{error:#}").into()));
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let quarter = self.quarter;
        let (figures, missing) = (self.figures(cx), self.missing_rates(cx));
        let folder = self.path.parent().unwrap_or(&self.path);
        let answer = cx.prompt_for_new_path(folder, Some(&files::copy_name(&self.path, quarter)));
        let (book, source) = (Arc::clone(&self.book), self.path.clone());
        self.saving = true;
        self.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let target = match answer.await {
                Ok(target) => target.context("the file window failed"),
                Err(error) => Err(error.into()),
            };
            let saved: Result<Option<Message>> = match target {
                Ok(None) => Ok(None),
                Err(error) => Err(error),
                Ok(Some(target)) => {
                    let mut text = format!(
                        "{} filled for {}. Open the copy in Excel to calculate it.",
                        text::count(figures.len(), "cell"),
                        text::quarter(quarter)
                    );
                    if !missing.is_empty() {
                        text.push_str(" Rates still missing: ");
                        text.push_str(&text::months(&missing));
                        text.push('.');
                    }
                    cx.background_spawn(async move {
                        files::save(&book, &source, &target, &figures)?;
                        info!(cells = figures.len(), "saved a filled copy");
                        Ok(Some(Message::Saved {
                            path: target,
                            text: text.into(),
                        }))
                    })
                    .await
                }
            };
            this.update(cx, |this, cx| {
                this.saving = false;
                match saved {
                    Ok(message) => this.message = message,
                    Err(error) => this.fail(&error, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let quarters: Vec<_> = self
            .quarters
            .iter()
            .map(|&quarter| {
                Button::new(("review-quarter", usize::from(quarter.number())))
                    .small()
                    .label(text::quarter(quarter))
                    .selected(quarter == self.quarter)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_quarter(quarter, cx)))
            })
            .collect();
        let pages = [
            ("Autoshipment", Page::Autoship, self.autoship.is_some()),
            ("Supplier reports", Page::Reports, self.reports.is_some()),
        ]
        .into_iter()
        .enumerate()
        .filter(|(_, (.., has_files))| *has_files)
        .map(|(index, (name, page, _))| {
            Button::new(("review-page", index))
                .label(name)
                .selected(page == self.page)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page = page;
                    cx.notify();
                }))
        })
        .collect::<Vec<_>>();
        h_flex()
            .gap_4()
            .child(
                Button::new("review-back")
                    .ghost()
                    .label("← Files")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
            )
            .child(h_flex().gap_1().children(pages))
            .child(h_flex().gap_1().children(quarters))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(files::file_name(&self.path)),
            )
    }

    fn message(&self) -> Option<impl IntoElement> {
        Some(match self.message.as_ref()? {
            Message::Error(error) => div()
                .id("review-error")
                .test_support()
                .child(Alert::error("review-error-text", error.clone())),
            Message::Saved { path, text } => {
                let shown = path.clone();
                let name = files::file_name(path);
                div().id("review-saved").test_support().child(
                    h_flex()
                        .gap_3()
                        .child(
                            div().flex_1().child(
                                Alert::success("review-saved-text", text.clone())
                                    .title(format!("Saved {name}")),
                            ),
                        )
                        .child(
                            Button::new("review-reveal")
                                .label("Show in folder")
                                .on_click(move |_, _, cx| cx.reveal_path(&shown)),
                        ),
                )
            }
        })
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let filled = self.figures(cx).len();
        let missing = self.missing_rates(cx);
        let unfinished = self.quarter >= self.today;
        let split = self
            .reports
            .as_ref()
            .map(|page| page.read(cx).review(cx))
            .filter(|review| review.split_mismatch())
            .map(|review| review.sheets().split.quarter());
        let warning = cx.theme().warning;
        h_flex()
            .gap_4()
            .child(format!("{} will be filled", text::count(filled, "cell")))
            .when(unfinished, |footer| {
                footer.child(
                    div()
                        .id("review-unfinished")
                        .test_support()
                        .text_color(warning)
                        .child("⚠ The quarter isn't over yet"),
                )
            })
            .when(!missing.is_empty(), |footer| {
                footer.child(
                    div()
                        .text_color(warning)
                        .child(format!("⚠ Rates missing: {}", text::months(&missing))),
                )
            })
            .when_some(split, |footer, quarter| {
                let set_to =
                    quarter.map_or_else(|| "several quarters or none".to_owned(), text::quarter);
                footer.child(
                    div()
                        .id("review-split")
                        .test_support()
                        .text_color(warning)
                        .child(format!("⚠ FC Split quarterly is set to {set_to}")),
                )
            })
            .child(div().flex_1())
            .child(
                Button::new("review-save")
                    .primary()
                    .label("Save filled copy…")
                    .disabled(filled == 0)
                    .loading(self.saving)
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            )
    }
}

/// A list's name.
fn tab_name(tab: Tab) -> &'static str {
    match tab {
        Tab::ToDo => "To do",
        Tab::Ready => "Ready",
        Tab::Differs => "Differs",
        Tab::Same => "Same",
        Tab::All => "All",
    }
}

impl Render for Review {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::Autoship => self.autoship.clone().map(IntoElement::into_any_element),
            Page::Reports => self.reports.clone().map(IntoElement::into_any_element),
        };
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(self.header(cx))
            .children(self.message())
            .child(div().flex_1().min_h_0().children(page))
            .child(self.footer(cx))
    }
}
