//! The review of every row, and saving the filled copy.

mod detail;
mod table;

use std::{path::PathBuf, sync::Arc};

use anyhow::{Context as _, Result};
use gpui_kit::{
    App, AppContext, Context, Div, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable, Sizable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};
use soda_core::{Decision, Quarter, RowKey};
use tracing::{error, info};

use self::{
    detail::{Decided, Detail, Shown},
    table::Rows,
};
use crate::{
    app::SharedStore,
    book::Book,
    files::{self, Loaded},
    session::{Session, Tab},
    text,
};

/// The user wants to choose other files.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Closed;

/// How the last action went.
enum Message {
    Saved { path: PathBuf, text: SharedString },
    Error(SharedString),
}

/// The review.
pub(crate) struct Review {
    path: PathBuf,
    book: Arc<Book>,
    store: SharedStore,
    /// The quarter of the day the app was started.
    today: Quarter,
    /// Holds the review's state as its data source.
    table: Entity<TableState<Rows>>,
    detail: Entity<Detail>,
    search: Entity<InputState>,
    selected: Option<usize>,
    saving: bool,
    message: Option<Message>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<Closed> for Review {}

impl Review {
    /// A review of the files that were read.
    pub(crate) fn new(
        loaded: Loaded,
        store: SharedStore,
        today: Quarter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let detail = cx.new(|cx| Detail::new(loaded.session.query(), window, cx));
        let rows = Rows::new(loaded.session);
        let table = cx.new(|cx| {
            TableState::new(rows, window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscriptions = [
            // A tick changes the figures in the panel and the totals below.
            cx.observe_in(&table, window, |this, _, window, cx| {
                this.show_selected(window, cx);
            }),
            cx.subscribe_in(&table, window, |this, table, event, window, cx| {
                if let TableEvent::SelectRow(place) = event
                    && let Some(index) = table.read(cx).delegate().at(*place)
                {
                    this.select(index, window, cx);
                }
            }),
            cx.subscribe_in(&detail, window, |this, _, event: &Decided, _, cx| {
                this.decide(event.0, event.1.clone(), cx);
            }),
            cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = search.read(cx).value().to_string();
                    this.change(cx, |rows| rows.set_search(text));
                }
            }),
        ];
        Self {
            path: loaded.path,
            book: Arc::new(loaded.book),
            store,
            today,
            table,
            detail,
            search,
            selected: None,
            saving: false,
            message: None,
            _subscriptions: subscriptions,
        }
    }

    /// The state of every row.
    pub(crate) fn session<'a>(&self, cx: &'a App) -> &'a Session {
        &self.table.read(cx).delegate().session
    }

    /// The list being shown.
    #[cfg(test)]
    pub(crate) fn tab(&self, cx: &App) -> Tab {
        self.table.read(cx).delegate().tab()
    }

    /// Shows a row in the panel.
    pub(crate) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(index);
        self.show_selected(window, cx);
    }

    fn show_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self
            .selected
            .and_then(|index| Shown::new(self.session(cx), index));
        self.detail
            .update(cx, |detail, cx| detail.show(shown, window, cx));
        cx.notify();
    }

    /// Changes the rows and shows the table afresh.
    fn change<T>(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Rows) -> T) -> T {
        self.table.update(cx, |table, cx| {
            let result = change(table.delegate_mut());
            table.refresh(cx);
            cx.notify();
            result
        })
    }

    fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.change(cx, |rows| rows.set_tab(tab));
        self.table.update(cx, TableState::clear_selection);
    }

    fn decide(&mut self, index: usize, decision: Decision, cx: &mut Context<Self>) {
        let saved = decision.clone();
        let key = self.change(cx, |rows| {
            let key = rows.session.decide(index, decision);
            rows.refresh();
            key
        });
        self.save_decisions(
            &key.map(|key| (key, saved)).into_iter().collect::<Vec<_>>(),
            cx,
        );
    }

    fn confirm_all(&mut self, cx: &mut Context<Self>) {
        let confirmed = self.change(cx, |rows| {
            let confirmed = rows.session.confirm_supported();
            rows.refresh();
            confirmed
        });
        self.save_decisions(&confirmed, cx);
    }

    fn save_decisions(&mut self, decisions: &[(RowKey, Decision)], cx: &mut Context<Self>) {
        let result = self
            .store
            .borrow_mut()
            .save_decisions(decisions.iter().map(|(key, decision)| (key, decision)));
        if let Err(error) = result {
            self.fail(&error, cx);
        }
    }

    fn set_quarter(&mut self, quarter: Quarter, cx: &mut Context<Self>) {
        self.message = None;
        self.change(cx, |rows| {
            rows.session.set_quarter(quarter);
            rows.refresh();
        });
    }

    fn fail(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        error!(error = format!("{error:#}"), "the review failed");
        self.message = Some(Message::Error(format!("{error:#}").into()));
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let session = self.session(cx);
        let (quarter, figures) = (session.quarter(), session.figures());
        let missing = session.missing_rates();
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
                        files::save(&book, &source, &target, quarter, &figures)?;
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
        let session = self.session(cx);
        let shown = session.quarter();
        let supported = session.supported();
        // The workbook covers one year: the latest one in the query.
        let year = session.query().quarters().last().map(|last| last.year());
        let quarters: Vec<_> = session
            .query()
            .quarters()
            .into_iter()
            .filter(|quarter| Some(quarter.year()) == year)
            .map(|quarter| {
                Button::new(("review-quarter", usize::from(quarter.number())))
                    .small()
                    .label(text::quarter(quarter))
                    .selected(quarter == shown)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_quarter(quarter, cx)))
            })
            .collect();
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        h_flex()
            .gap_3()
            .child(
                Button::new("review-back")
                    .ghost()
                    .label("← Files")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
            )
            .child(div().text_lg().child("Autoshipment"))
            .child(h_flex().gap_1().children(quarters))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(name.into_owned()),
            )
            .when(supported > 0, |header| {
                header.child(
                    Button::new("review-confirm-all")
                        .primary()
                        .label(format!(
                            "Confirm {} that fit your figures",
                            text::count(supported, "rule")
                        ))
                        .on_click(cx.listener(|this, _, _, cx| this.confirm_all(cx))),
                )
            })
    }

    fn lists(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.table.read(cx).delegate();
        let shown = rows.tab();
        let tabs: Vec<_> = Tab::ALL
            .into_iter()
            .enumerate()
            .map(|(index, tab)| {
                let count = rows
                    .session
                    .lines()
                    .iter()
                    .filter(|line| line.is_in(tab))
                    .count();
                let name = match tab {
                    Tab::ToDo => "To do",
                    Tab::Ready => "Ready",
                    Tab::Differs => "Differs",
                    Tab::Same => "Same",
                    Tab::All => "All",
                };
                Button::new(("review-tab", index))
                    .ghost()
                    .label(format!("{name}  {count}"))
                    .selected(tab == shown)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_tab(tab, cx)))
            })
            .collect();
        h_flex()
            .justify_between()
            .child(h_flex().gap_1().children(tabs))
            .child(Input::new(&self.search).w(px(260.)).cleanable(true))
    }

    fn message(&self) -> Option<impl IntoElement> {
        Some(match self.message.as_ref()? {
            Message::Error(error) => div()
                .id("review-error")
                .test_support()
                .child(Alert::error("review-error-text", error.clone())),
            Message::Saved { path, text } => {
                let shown = path.clone();
                let name = path.file_name().unwrap_or_default().to_string_lossy();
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
        let session = self.session(cx);
        let filled = session.figures().len();
        let missing = session.missing_rates();
        let unfinished = session.quarter() >= self.today;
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

impl Render for Review {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(self.header(cx))
            .children(self.message())
            .child(self.lists(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .items_start()
                    .child(
                        div()
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .child(DataTable::new(&self.table).accessibility_label("Rows")),
                    )
                    .child(
                        div()
                            .id("review-detail")
                            .h_full()
                            .w(px(380.))
                            .flex_none()
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded(cx.theme().radius)
                            .child(self.detail.clone()),
                    ),
            )
            .child(self.footer(cx))
    }
}
