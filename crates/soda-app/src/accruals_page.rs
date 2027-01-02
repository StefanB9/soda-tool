//! The accruals page: a month's closing, what counts in it, and its file.

mod adjustments;
mod cutoff;
mod panel;
mod sap;
mod table;
mod write;

use std::path::PathBuf;

use anyhow::Result;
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
use soda_core::{AccrualDecision, AccrualSource, Counts, Month};
use tracing::error;

use self::{adjustments::Form, sap::LinkForm, table::Rows};
use crate::{
    accruals::{AccrualList, AccrualTab, Remembered, closing_month},
    app::{SharedStore, Today},
    files::file_name,
    panel::beside,
    review::Closed,
    text,
};

/// How the last action went.
enum Message {
    /// The written file.
    Written(PathBuf),
    Note(SharedString),
    Error(SharedString),
}

/// The page.
pub(crate) struct AccrualsPage {
    path: PathBuf,
    store: SharedStore,
    today: Today,
    /// Holds the closing as its data source.
    table: Entity<TableState<Rows>>,
    search: Entity<InputState>,
    selected: Option<usize>,
    /// Why the selected draft or estimate counts.
    note: Entity<InputState>,
    /// Where it shall count.
    counts: Counts,
    /// The last day whose postings count.
    cut_off: Entity<InputState>,
    /// True if that is no usable day yet.
    is_cut_off_wrong: bool,
    form: Form,
    link: LinkForm,
    writing: bool,
    message: Option<Message>,
    _subscriptions: [Subscription; 6],
}

impl EventEmitter<Closed> for AccrualsPage {}

impl AccrualsPage {
    /// The closing of the workbook in a file.
    pub(crate) fn new(
        path: PathBuf,
        list: AccrualList,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let form = Form::new(&list, window, cx);
        let link = LinkForm::new(list.month().quarter(), window, cx);
        let cut_off = cutoff::input(&list, window, cx);
        let accounts = store.borrow().accrual_accounts();
        let problem = accounts
            .map(|accounts| form.set_accounts(&accounts, window, cx))
            .err();
        let table = cx.new(|cx| {
            TableState::new(Rows::new(list), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let note = cx.new(|cx| InputState::new(window, cx).placeholder("Why? A note is needed"));
        let redraw = |_: &mut Self, _, event: &InputEvent, cx: &mut Context<Self>| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        };
        let subscriptions = [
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
                    this.change_table(cx, |rows| rows.set_search(text));
                }
            }),
            cx.subscribe(&cut_off, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.change_cut_off(cx);
                }
            }),
            // The buttons depend on the texts.
            cx.subscribe(&note, redraw),
            cx.subscribe(form.reason(), redraw),
            cx.subscribe(link.note(), redraw),
        ];
        Self {
            path,
            store: store.clone(),
            today,
            table,
            search,
            selected: None,
            note,
            counts: Counts::default(),
            cut_off,
            is_cut_off_wrong: false,
            form,
            link,
            writing: false,
            message: problem.map(|error| Message::Error(format!("{error:#}").into())),
            _subscriptions: subscriptions,
        }
    }

    fn list<'a>(&self, cx: &'a App) -> &'a AccrualList {
        &self.table.read(cx).delegate().list
    }

    fn tab(&self, cx: &App) -> AccrualTab {
        self.table.read(cx).delegate().tab()
    }

    /// Shows a line next to the table, with what the user decided about it.
    pub(crate) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.list(cx);
        let key = list.key(self.tab(cx), index);
        let decision = key.map(|key| list.decision(&key));
        let AccrualDecision { counts, note } = decision.unwrap_or_default();
        self.selected = Some(index);
        self.counts = counts;
        self.note
            .update(cx, |input, cx| input.set_value(note, window, cx));
        cx.notify();
    }

    /// Changes what the table shows; nothing stays selected.
    fn change_table(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Rows)) {
        self.selected = None;
        self.table.update(cx, |table, cx| {
            change(table.delegate_mut());
            table.clear_selection(cx);
            table.refresh(cx);
        });
        cx.notify();
    }

    /// The first line of the list shown.
    #[cfg(test)]
    pub(crate) fn first(&self, cx: &App) -> usize {
        let first = self.table.read(cx).delegate().at(0);
        first.unwrap_or_default()
    }

    /// True if missing purchases of any supplier are estimated.
    #[cfg(test)]
    pub(crate) fn is_estimated(&self, cx: &App) -> bool {
        let missing = self.list(cx).missing("");
        missing.iter().any(|(_, one)| one.estimated)
    }

    /// Shows a list.
    pub(crate) fn show_tab(&mut self, tab: AccrualTab, cx: &mut Context<Self>) {
        if matches!(self.message, Some(Message::Note(_))) {
            self.message = None;
        }
        self.change_table(cx, |rows| rows.set_tab(tab));
    }

    /// Puts the closing together again after something was saved.
    fn saved(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        self.show_month(result, self.list(cx).month(), cx);
    }

    fn show_month(&mut self, result: Result<()>, month: Month, cx: &mut Context<Self>) {
        let remembered = result.and_then(|()| Remembered::read(&self.store.borrow(), month));
        match remembered {
            Ok(remembered) => self.change_table(cx, |rows| {
                rows.list.set(remembered, month);
                rows.refresh();
            }),
            Err(error) => self.fail(&error, cx),
        }
    }

    fn fail(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        error!(error = format!("{error:#}"), "the accruals page failed");
        self.message = Some(Message::Error(format!("{error:#}").into()));
        cx.notify();
    }

    /// Remembers what the user decided about the selected line.
    fn decide(&mut self, cx: &mut Context<Self>) {
        let list = self.list(cx);
        let tab = self.tab(cx);
        let Some(key) = self.selected.and_then(|index| list.key(tab, index)) else {
            return;
        };
        let decision = AccrualDecision {
            counts: self.counts,
            note: self.note.read(cx).value().trim().to_owned(),
        };
        let store = self.store.borrow();
        let saved = store.save_accrual_decision(list.month(), &key, &decision);
        drop(store);
        self.message = None;
        self.saved(saved, cx);
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let list = self.list(cx);
        let shown = self.tab(cx);
        let tabs: Vec<_> = AccrualTab::ALL
            .into_iter()
            .enumerate()
            .map(|(index, tab)| {
                let name = match tab {
                    AccrualTab::Summary => "Summary",
                    AccrualTab::Conditions => "Conditions",
                    AccrualTab::Drafts => "Not signed",
                    AccrualTab::Estimates => "Estimates",
                    AccrualTab::Adjustments => "Adjustments",
                    AccrualTab::Changes => "Changes",
                    AccrualTab::Sap => "SAP",
                    AccrualTab::Missing => "Missing reports",
                    AccrualTab::Later => "After the cut-off",
                };
                Button::new(("accruals-tab", index))
                    .ghost()
                    .label(format!("{name}  {}", list.count(tab)))
                    .selected(tab == shown)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_tab(tab, cx)))
            })
            .collect();
        let month = list.month();
        let months: Vec<_> = list
            .quarters()
            .into_iter()
            .filter_map(|quarter| Some((quarter, closing_month(quarter)?)))
            .map(|(quarter, one)| {
                Button::new(("accruals-month", usize::from(one.number())))
                    .ghost()
                    .label(text::quarter(quarter))
                    .selected(one == month)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.message = None;
                        this.show_month(Ok(()), one, cx);
                        this.fill_cut_off(window, cx);
                    }))
            })
            .collect();
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        Button::new("accruals-back")
                            .ghost()
                            .label("← Files")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
                    )
                    .child(h_flex().gap_1().children(months))
                    .children(self.cut_off_field(cx))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .child(file_name(&self.path)),
                    )
                    .child(
                        div()
                            .id("accruals-search")
                            .test_support()
                            .w_48()
                            .child(Input::new(&self.search)),
                    ),
            )
            .child(h_flex().flex_wrap().gap_1().children(tabs))
    }

    fn message(&self) -> Option<Div> {
        let shown =
            |id: &'static str, alert: Alert| div().child(div().id(id).test_support().child(alert));
        Some(match self.message.as_ref()? {
            Message::Error(error) => shown(
                "accruals-error",
                Alert::error("accruals-error-text", error.clone()),
            ),
            Message::Note(note) => shown(
                "accruals-note",
                Alert::success("accruals-note-text", note.clone()),
            ),
            Message::Written(path) => {
                let text = format!("Written: {}", file_name(path));
                let path = path.clone();
                h_flex()
                    .gap_3()
                    .child(
                        shown(
                            "accruals-written",
                            Alert::success("accruals-written-text", text),
                        )
                        .flex_1(),
                    )
                    .child(
                        Button::new("accruals-reveal")
                            .label("Show in folder")
                            .on_click(move |_, _, cx| cx.reveal_path(&path)),
                    )
            }
        })
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let list = self.list(cx);
        let totals = list.totals();
        let unknown = list.closing().unknown();
        let (invoices, mut warnings) = match list.invoices().state() {
            Ok(state) => (Some(state), Vec::new()),
            Err(warning) => (None, vec![("accruals-no-sap", warning.to_owned())]),
        };
        warnings.extend(self.cut_off_warning(cx));
        if list.month().quarter() >= self.today.quarter {
            warnings.push(("accruals-early", "⚠ The quarter isn't over yet".to_owned()));
        }
        let strangers = list.strangers_total();
        if !strangers.is_zero() {
            let amount = text::amount(strangers);
            let text =
                format!("⚠ {amount} EUR invoiced for conditions not in the workbook, see SAP");
            warnings.push(("accruals-strangers", text));
        }
        let undecided = list.undecided();
        if undecided > 0 {
            let text = text::count(undecided, "shared level or maximum");
            let text = format!("⚠ {text} of another year not decided, see Calculate");
            warnings.push(("accruals-undecided", text));
        }
        if unknown > 0 {
            let lines = text::count(unknown, "line");
            warnings.push(("accruals-unknown", format!("⚠ {lines} without an amount")));
        }
        let open = list.unanswered().len();
        if open > 0 {
            let open = text::count(open, "earlier adjustment");
            warnings.push(("accruals-unanswered", format!("⚠ {open} to confirm")));
        }
        h_flex()
            .gap_4()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .flex_wrap()
                    .gap_x_4()
                    .children(
                        [
                            ("To be invoiced", totals.to_invoice),
                            ("Accrual", totals.accrual),
                        ]
                        .map(|(name, part)| {
                            let (ifrs, hgb) = (text::amount(part.ifrs), text::amount(part.hgb));
                            format!("{name}: IFRS {ifrs} · HGB {hgb} EUR")
                        }),
                    )
                    .children(
                        invoices.map(|state| {
                            div().text_color(cx.theme().muted_foreground).child(state)
                        }),
                    )
                    .children(warnings.into_iter().map(|(id, warning)| {
                        div()
                            .id(id)
                            .test_support()
                            .text_color(cx.theme().warning)
                            .child(warning)
                    })),
            )
            .child(
                Button::new("accruals-write")
                    .primary()
                    .label("Write file…")
                    .loading(self.writing)
                    // An old adjustment must not be forgotten.
                    .disabled(open > 0 || self.is_cut_off_wrong)
                    .on_click(cx.listener(|this, _, _, cx| this.write(cx))),
            )
    }

    /// What the list is about, where that is not obvious.
    fn explanation(&self, cx: &App) -> Option<String> {
        let list = self.list(cx);
        Some(match self.tab(cx) {
            AccrualTab::Drafts => "Nothing here counts without a tick and a note. The value is \
                                   spread over the year."
                .to_owned(),
            AccrualTab::Estimates => "What a supplier is expected to give besides the recorded \
                                      conditions. Nothing counts without a tick and a note."
                .to_owned(),
            AccrualTab::Missing => "No purchases in the latest quarters. For IFRS each of them \
                                    counts as a quarter of the expected year, until the report is \
                                    in the workbook."
                .to_owned(),
            AccrualTab::Changes => match list.last() {
                Some(file) => format!(
                    "Compared with {}, written on {}.",
                    file.name,
                    text::day(file.day)
                ),
                None => "No file was written for this closing yet.".to_owned(),
            },
            AccrualTab::Conditions => "What is due and not invoiced is still to be invoiced; the \
                                       rest of what is earned is the accrual."
                .to_owned(),
            AccrualTab::Later => cutoff::explanation(list),
            _ => return None,
        })
    }

    /// True if the user decides about a line.
    fn is_proposal(source: AccrualSource) -> bool {
        matches!(source, AccrualSource::Draft | AccrualSource::Estimate)
    }
}

impl Render for AccrualsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let table = DataTable::new(&self.table).accessibility_label("Accruals");
        let explanation = self
            .explanation(cx)
            .map(|text| div().text_color(cx.theme().muted_foreground).child(text));
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(self.header(cx))
            .children(self.message())
            .children(explanation)
            .map(|page| match self.tab(cx) {
                AccrualTab::Summary | AccrualTab::Changes | AccrualTab::Later => {
                    page.child(div().flex_1().min_h_0().child(table))
                }
                AccrualTab::Sap => page.child(self.sap_view(cx)),
                AccrualTab::Adjustments => page.child(self.adjustments_view(cx)),
                tab => {
                    let panel = if tab == AccrualTab::Missing {
                        self.missing_panel(cx)
                    } else {
                        self.panel(cx)
                    };
                    page.child(beside(table, "accruals-panel", panel, cx))
                }
            })
            .child(self.footer(cx))
    }
}
