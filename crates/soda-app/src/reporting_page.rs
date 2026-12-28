//! The page with the suppliers' reports: whom to remind and what to enter.

mod panel;
mod table;

use anyhow::Result;
use gpui_kit::{
    App, AppContext, Context, Div, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{
        Disableable, Selectable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div, px,
};
use soda_core::{ReportStatus, ReportStep, Rhythm};
use tracing::error;

use self::table::Lines;
pub(crate) use self::table::ReportItem;
use crate::{
    app::{SharedStore, Today},
    panel::beside,
    reporting::{ReportTab, ReportingList},
    review::Closed,
    text,
};

/// The page.
pub(crate) struct ReportingPage {
    store: SharedStore,
    today: Today,
    /// Holds the reports as its data source.
    table: Entity<TableState<Lines>>,
    selected: Option<ReportItem>,
    note: Entity<InputState>,
    /// A supplier to add.
    name: Entity<InputState>,
    error: Option<SharedString>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<Closed> for ReportingPage {}

impl ReportingPage {
    /// The reports of a workbook's suppliers.
    pub(crate) fn new(
        list: ReportingList,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let table = cx.new(|cx| {
            TableState::new(Lines::new(list), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let note = cx.new(|cx| InputState::new(window, cx).placeholder("Note"));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Another supplier"));
        let subscriptions = [
            cx.subscribe_in(&table, window, |this, table, event, window, cx| {
                if let TableEvent::SelectRow(place) = event {
                    let item = table.read(cx).delegate().at(*place).cloned();
                    if item.is_some() && this.selected != item {
                        this.select(item, window, cx);
                    }
                }
            }),
            // The button depends on the text.
            cx.subscribe(&name, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        Self {
            store: store.clone(),
            today,
            table,
            selected: None,
            note,
            name,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    fn list<'a>(&self, cx: &'a App) -> &'a ReportingList {
        &self.table.read(cx).delegate().list
    }

    /// What the list shows.
    #[cfg(test)]
    pub(crate) fn shown(&self, cx: &App) -> Vec<ReportItem> {
        let lines = self.table.read(cx).delegate();
        (0..).map_while(|place| lines.at(place).cloned()).collect()
    }

    /// Shows a line. A note typed for the one before is kept.
    pub(crate) fn select(
        &mut self,
        item: Option<ReportItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_note(cx);
        let note = item.as_ref().and_then(|item| self.status(item, cx));
        let note = note.map_or_else(String::new, |status| status.note);
        self.selected = item;
        self.note
            .update(cx, |input, cx| input.set_value(note, window, cx));
        cx.notify();
    }

    fn status(&self, item: &ReportItem, cx: &App) -> Option<ReportStatus> {
        let ReportItem::Report(supplier, period) = item else {
            return None;
        };
        Some(self.list(cx).line(supplier, *period).status)
    }

    fn keep_note(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = self.selected.clone()
            && let Some(mut status) = self.status(&item, cx)
        {
            let typed = self.note.read(cx).value().trim().to_owned();
            if status.note != typed {
                status.note = typed;
                self.save(&item, &status, cx);
            }
        }
    }

    /// Remembers how far a report is.
    fn save(&mut self, item: &ReportItem, status: &ReportStatus, cx: &mut Context<Self>) {
        if let ReportItem::Report(supplier, period) = item {
            let report = (supplier.as_str(), *period, status);
            let saved = self.store.borrow_mut().save_reports([report]);
            self.saved(saved, cx);
        }
    }

    /// Moves the selected report to a step and shows the next one of the
    /// list.
    fn set_step(&mut self, step: ReportStep, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_note(cx);
        let Some(ReportItem::Report(supplier, period)) = self.selected.clone() else {
            return;
        };
        let line = self.list(cx).line(&supplier, period);
        let mut status = line.status.clone();
        status.set(step, self.today.day, line.in_workbook());
        let item = ReportItem::Report(supplier, period);
        self.change(window, cx, |this, cx| this.save(&item, &status, cx));
    }

    /// Changes something and goes on to the next line if the selected one
    /// leaves the list.
    fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        let place = self.place(cx);
        change(self, cx);
        if self.place(cx).is_some() {
            return;
        }
        let lines = self.table.read(cx).delegate();
        let place = place.map(|place| place.min(lines.len().saturating_sub(1)));
        let item = place.and_then(|place| lines.at(place)).cloned();
        self.table
            .update(cx, |table, cx| match place.filter(|_| item.is_some()) {
                Some(place) => table.set_selected_row(place, cx),
                None => table.clear_selection(cx),
            });
        self.select(item, window, cx);
    }

    fn place(&self, cx: &App) -> Option<usize> {
        let lines = self.table.read(cx).delegate();
        self.selected.as_ref().and_then(|item| lines.place(item))
    }

    /// Remembers how often a supplier reports.
    fn set_rhythm(&mut self, supplier: &str, rhythm: Option<Rhythm>, cx: &mut Context<Self>) {
        let saved = self
            .store
            .borrow_mut()
            .save_report_senders([(supplier, rhythm)]);
        self.saved(saved, cx);
    }

    /// Every supplier that is not decided reports each quarter.
    fn confirm_all(&mut self, cx: &mut Context<Self>) {
        let list = self.list(cx).clone();
        let undecided = list.undecided().into_iter();
        let senders = undecided.map(|name| (name, Some(Rhythm::Quarterly)));
        let saved = self.store.borrow_mut().save_report_senders(senders);
        self.saved(saved, cx);
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if !name.is_empty() {
            self.set_rhythm(&name, Some(Rhythm::Quarterly), cx);
            self.name
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.select(Some(ReportItem::Sender(name)), window, cx);
        }
    }

    /// Shows what the database has after a change.
    fn saved(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        match result.and_then(|()| self.store.borrow().reporting()) {
            Ok(saved) => {
                self.error = None;
                self.table.update(cx, |table, cx| {
                    let lines = table.delegate_mut();
                    lines.list.set_saved(saved);
                    lines.refresh();
                    table.refresh(cx);
                });
            }
            Err(error) => {
                error!(error = format!("{error:#}"), "the reports page failed");
                self.error = Some(format!("{error:#}").into());
            }
        }
        cx.notify();
    }

    fn show_tab(&mut self, tab: ReportTab, window: &mut Window, cx: &mut Context<Self>) {
        self.select(None, window, cx);
        self.table.update(cx, |table, cx| {
            table.delegate_mut().show(tab);
            table.clear_selection(cx);
            table.refresh(cx);
        });
        cx.notify();
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let lines = self.table.read(cx).delegate();
        let tabs = ReportTab::ALL.into_iter().enumerate().map(|(index, tab)| {
            let name = match tab {
                ReportTab::Missing => "Missing",
                ReportTab::Requested => "Requested",
                ReportTab::Arrived => "To enter",
                ReportTab::Entered => "Entered",
                ReportTab::NotDue => "Not due yet",
                ReportTab::Senders => "Suppliers",
            };
            Button::new(("reporting-tab", index))
                .ghost()
                .label(format!("{name}  {}", lines.count(tab)))
                .selected(tab == lines.tab())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_tab(tab, window, cx);
                }))
        });
        h_flex()
            .gap_4()
            .child(
                Button::new("reporting-back")
                    .ghost()
                    .label("← Files")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.keep_note(cx);
                        cx.emit(Closed);
                    })),
            )
            .child(h_flex().gap_1().children(tabs))
    }

    /// What can be done about all suppliers.
    fn senders_bar(&self, cx: &Context<Self>) -> Div {
        let undecided = self.list(cx).undecided().len();
        let is_empty = self.name.read(cx).value().trim().is_empty();
        h_flex()
            .gap_2()
            .children((undecided > 0).then(|| {
                let suppliers = text::count(undecided, "new supplier");
                Button::new("reporting-confirm-all")
                    .primary()
                    .label(format!("{suppliers}: all report quarterly"))
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_all(cx)))
            }))
            .child(
                div()
                    .id("reporting-name")
                    .test_support()
                    .w(px(200.))
                    .child(Input::new(&self.name)),
            )
            .child(
                Button::new("reporting-add")
                    .label("Add")
                    .disabled(is_empty)
                    .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
            )
    }
}

impl Render for ReportingPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = self.error.clone().map(|error| {
            div()
                .id("reporting-error")
                .test_support()
                .child(Alert::error("reporting-error-text", error))
        });
        let is_senders = self.table.read(cx).delegate().tab() == ReportTab::Senders;
        let table = DataTable::new(&self.table).accessibility_label("Reports");
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(self.header(cx))
            .children(is_senders.then(|| self.senders_bar(cx)))
            .children(error)
            .child(beside(table, "reporting-panel", self.panel(cx), cx))
    }
}
