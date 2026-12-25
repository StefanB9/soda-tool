//! The outputs page: what is open for accounting, and the files for it.

mod corrections;
mod files;
mod panel;
mod table;

use std::path::PathBuf;

use gpui_kit::{
    App, AppContext, Context, Div, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use tracing::error;

use self::{corrections::Corrections, files::CodeInputs, table::Amounts};
use crate::{
    app::{SharedStore, Today},
    files::file_name,
    outputs::{OutputList, OutputTab, corrections::Reason, words},
    panel::beside,
    review::Closed,
    text,
};

/// How the last action went.
enum Message {
    /// The written files and what to say about them.
    Written(PathBuf, SharedString),
    Note(SharedString),
    Error(SharedString),
}

/// What the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Amounts,
    Corrections,
    Files,
}

/// What is being done in the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Load,
    Write,
}

/// The page.
pub(crate) struct OutputsPage {
    path: PathBuf,
    store: SharedStore,
    today: Today,
    /// Holds the amounts as its data source.
    table: Entity<TableState<Amounts>>,
    search: Entity<InputState>,
    codes: CodeInputs,
    selected: Option<usize>,
    corrections: Entity<TableState<Corrections>>,
    /// Why the selected amount changed.
    reason: Entity<InputState>,
    view: View,
    working: Option<Work>,
    message: Option<Message>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<Closed> for OutputsPage {}

impl OutputsPage {
    /// The amounts of the workbook in a file.
    pub(crate) fn new(
        path: PathBuf,
        list: OutputList,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let codes = CodeInputs::new(window, cx);
        let known = store.borrow().service_codes();
        let problem = known.map(|known| codes.set(&known, window, cx)).err();
        let table = cx.new(|cx| {
            TableState::new(Amounts::new(list), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let reason = cx.new(|cx| InputState::new(window, cx).placeholder("Why did it change?"));
        let corrections = cx.new(|cx| {
            TableState::new(Corrections::default(), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .row_selectable(false)
                .sortable(false)
        });
        let subscriptions = [
            // A tick changes the totals below.
            cx.observe(&table, |_, _, cx| cx.notify()),
            cx.subscribe_in(&table, window, |this, table, event, window, cx| {
                if let TableEvent::SelectRow(place) = event
                    && let Some(index) = table.read(cx).delegate().at(*place)
                {
                    this.select(index, window, cx);
                }
            }),
            cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = search.read(cx).value().to_string();
                    this.change_table(cx, |amounts| amounts.set_search(text));
                    this.refresh_corrections(cx);
                }
            }),
            // The buttons depend on the text.
            cx.subscribe(&reason, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        let mut page = Self {
            path,
            store: store.clone(),
            today,
            table,
            search,
            codes,
            selected: None,
            corrections,
            reason,
            view: View::Amounts,
            working: None,
            message: problem.map(|error| Message::Error(format!("{error:#}").into())),
            _subscriptions: subscriptions,
        };
        page.refresh_corrections(cx);
        page
    }

    fn list<'a>(&self, cx: &'a App) -> &'a OutputList {
        &self.table.read(cx).delegate().list
    }

    /// Shows an amount next to the table, with the reason it changed for.
    pub(crate) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(index);
        let reason = match self.list(cx).reason(index) {
            Reason::Missing => String::new(),
            Reason::Before(reason) | Reason::Given(reason) => reason.to_owned(),
        };
        self.reason
            .update(cx, |input, cx| input.set_value(reason, window, cx));
        cx.notify();
    }

    /// Changes what the table shows; nothing stays selected.
    fn change_table(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Amounts)) {
        self.selected = None;
        self.table.update(cx, |table, cx| {
            change(table.delegate_mut());
            table.clear_selection(cx);
            table.refresh(cx);
        });
        cx.notify();
    }

    fn tick_supplier(&mut self, index: usize, ticked: bool, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            table.delegate_mut().list.tick_supplier(index, ticked);
            cx.notify();
        });
    }

    /// Takes a note away that the user has seen.
    fn clear_note(&mut self) {
        if matches!(self.message, Some(Message::Note(_))) {
            self.message = None;
        }
    }

    fn fail(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        error!(error = format!("{error:#}"), "the outputs page failed");
        self.message = Some(Message::Error(format!("{error:#}").into()));
        cx.notify();
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let amounts = self.table.read(cx).delegate();
        let shown = amounts.tab();
        let quarter = text::quarter(amounts.list.quarter());
        let known = amounts.list.files().len();
        let corrected = amounts.list.corrections(None, "").len();
        let tabs: Vec<_> = OutputTab::ALL
            .into_iter()
            .enumerate()
            .map(|(index, tab)| {
                let name = match tab {
                    OutputTab::Ready => "Ready",
                    OutputTab::Changed => "Changed",
                    OutputTab::Held => "Held back",
                    OutputTab::Done => "Invoiced",
                    OutputTab::Mismatch => "SAP differs",
                };
                let count = amounts.list.shown(tab, "").len();
                Button::new(("outputs-tab", index))
                    .ghost()
                    .label(format!("{name}  {count}"))
                    .selected(tab == shown && self.view == View::Amounts)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.view = View::Amounts;
                        this.clear_note();
                        this.change_table(cx, |amounts| amounts.set_tab(tab));
                    }))
            })
            .collect();
        let corrections = Button::new("outputs-corrections")
            .ghost()
            .label(format!("Corrections  {corrected}"))
            .selected(self.view == View::Corrections)
            .on_click(cx.listener(|this, _, _, cx| {
                this.view = View::Corrections;
                this.clear_note();
                cx.notify();
            }));
        let files = Button::new("outputs-files")
            .ghost()
            .label(format!("Accounting files  {known}"))
            .selected(self.view == View::Files)
            .on_click(cx.listener(|this, _, _, cx| {
                this.view = View::Files;
                cx.notify();
            }));
        h_flex()
            .gap_4()
            .child(
                Button::new("outputs-back")
                    .ghost()
                    .label("← Files")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
            )
            .child(
                h_flex()
                    .gap_1()
                    .children(tabs)
                    .child(corrections)
                    .child(files),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{quarter} · {}", file_name(&self.path))),
            )
            .when(self.view != View::Files, |header| {
                header.child(
                    div()
                        .id("outputs-search")
                        .test_support()
                        .w_48()
                        .child(Input::new(&self.search)),
                )
            })
    }

    fn message(&self) -> Option<impl IntoElement> {
        Some(match self.message.as_ref()? {
            Message::Error(error) => div()
                .id("outputs-error")
                .test_support()
                .child(Alert::error("outputs-error-text", error.clone())),
            Message::Note(note) => div()
                .id("outputs-note")
                .test_support()
                .child(Alert::success("outputs-note-text", note.clone())),
            Message::Written(path, text) => {
                let shown = path.clone();
                div().id("outputs-written").test_support().child(
                    h_flex()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .child(Alert::success("outputs-written-text", text.clone())),
                        )
                        .child(
                            Button::new("outputs-reveal")
                                .label("Show in folder")
                                .on_click(move |_, _, cx| cx.reveal_path(&shown)),
                        ),
                )
            }
        })
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let list = self.list(cx);
        let totals = list.totals();
        let unfinished = list.quarter() >= self.today.quarter;
        let empty = totals.is_empty();
        let (state, unsure) = match list.invoices().state() {
            Ok(state) => (state, false),
            Err(warning) => (warning.to_owned(), true),
        };
        // Many currencies need several lines; the button stays in view.
        let totals = h_flex()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .gap_x_4()
            .when(empty, |footer| footer.child("Nothing is ticked"))
            .children(totals.into_iter().enumerate().map(|(index, total)| {
                div()
                    .id(("outputs-total", index))
                    .test_support()
                    .child(format!(
                        "{} ({}): {} {}",
                        words::kind(total.kind),
                        total.count,
                        text::amount(total.amount),
                        total.currency
                    ))
            }))
            .child(
                div()
                    .id("outputs-sap")
                    .test_support()
                    .text_color(if unsure {
                        cx.theme().warning
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(state),
            )
            .when(unfinished, |footer| {
                footer.child(
                    div()
                        .text_color(cx.theme().warning)
                        .child("⚠ The quarter isn't over yet"),
                )
            });
        h_flex().gap_4().child(totals).child(
            Button::new("outputs-write")
                .primary()
                .label("Write files…")
                .disabled(empty || self.working == Some(Work::Load))
                .loading(self.working == Some(Work::Write))
                .on_click(cx.listener(|this, _, _, cx| this.write(cx))),
        )
    }
}

impl Render for OutputsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let table = DataTable::new(&self.table).accessibility_label("Amounts for accounting");
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(self.header(cx))
            .children(self.message())
            .child(match self.view {
                View::Amounts => beside(table, "outputs-panel", self.panel(cx), cx),
                View::Corrections => self.corrections_view(cx),
                View::Files => self.files_view(cx),
            })
            .child(self.footer(cx))
    }
}
