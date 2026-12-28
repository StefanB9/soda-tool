//! The page with the figures from supplier reports.

mod panel;
mod table;

use std::sync::Arc;

use anyhow::Result;
use gpui_kit::{
    App, AppContext, Context, Div, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window,
    component::{
        ActiveTheme, Selectable,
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
use soda_core::Quarter;

use self::{
    panel::{Change, Panel},
    table::Entries,
};
use super::{NotSaved, tab_name};
use crate::{
    app::SharedStore,
    reporting::note_arrivals,
    reports::{Item, ReportReview},
    session::Tab,
    text,
};

/// The page.
pub(crate) struct ReportsPage {
    store: SharedStore,
    /// Today, counted from 1970-01-01.
    day: u32,
    /// Holds the review's state as its data source.
    table: Entity<TableState<Entries>>,
    panel: Entity<Panel>,
    search: Entity<InputState>,
    /// The entry in the panel; its position changes with every choice.
    selected: Option<Item>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<NotSaved> for ReportsPage {}

impl ReportsPage {
    /// A page for the opened reports.
    pub(super) fn new(
        review: ReportReview,
        store: SharedStore,
        day: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let panel = cx.new(|_| Panel::new());
        let table = cx.new(|cx| {
            TableState::new(Entries::new(review), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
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
            cx.subscribe_in(&panel, window, |this, _, event: &Change, window, cx| {
                this.apply(event, window, cx);
            }),
            cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = search.read(cx).value().to_string();
                    this.change(cx, |entries| entries.set_search(text));
                }
            }),
        ];
        Self {
            store,
            day,
            table,
            panel,
            search,
            selected: None,
            _subscriptions: subscriptions,
        }
    }

    /// The state of every cell.
    pub(crate) fn review<'a>(&self, cx: &'a App) -> &'a ReportReview {
        &self.table.read(cx).delegate().review
    }

    /// Shows an entry in the panel.
    pub(crate) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = self
            .review(cx)
            .entries()
            .get(index)
            .map(|entry| entry.item.clone());
        self.show_selected(window, cx);
    }

    /// Changes to another quarter; the panel would show the old one.
    pub(super) fn set_quarter(&mut self, quarter: Quarter, cx: &mut Context<Self>) {
        self.change(cx, |entries| {
            entries.review.set_quarter(quarter);
            entries.refresh();
        });
        self.selected = None;
        self.table.update(cx, TableState::clear_selection);
        self.panel.update(cx, Panel::clear);
    }

    fn show_selected(&self, window: &mut Window, cx: &mut Context<Self>) {
        // Copied: the panel cannot be changed while the review is borrowed.
        let review = self.review(cx).clone();
        let selected = self.selected.as_ref();
        self.panel.update(cx, |panel, cx| {
            panel.show(&review, selected, window, cx);
        });
        cx.notify();
    }

    /// Changes the entries and shows the table afresh.
    fn change<T>(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Entries) -> T) -> T {
        self.table.update(cx, |table, cx| {
            let result = change(table.delegate_mut());
            table.refresh(cx);
            cx.notify();
            result
        })
    }

    fn show_tab(&self, tab: Tab, cx: &mut Context<Self>) {
        self.change(cx, |entries| entries.set_tab(tab));
        self.table.update(cx, TableState::clear_selection);
    }

    /// Applies what the user chose in the panel, and remembers it.
    fn apply(&mut self, change: &Change, window: &mut Window, cx: &mut Context<Self>) {
        self.change(cx, |entries| {
            let review = &mut entries.review;
            match change.clone() {
                Change::Supplier(file, id) => review.set_supplier(file, id),
                Change::Row(file, group, name) => review.set_row(file, &group, name),
                Change::RatesCount(file, count) => review.set_rates_count(file, count),
                Change::Vat(key, vat) => review.set_vat(key, vat),
                Change::Confirm(file) => review.confirm(file),
            }
            entries.refresh();
        });
        self.table.update(cx, TableState::clear_selection);
        // Another VAT column makes it another cell.
        if let (Change::Vat(key, _), Some(Item::Cell(old))) = (change, &self.selected) {
            let row = old.row;
            let moved = self.review(cx).entries().iter().find_map(|entry| {
                matches!(&entry.item, Item::Cell(cell) if cell.row == row && cell.key == *key)
                    .then(|| entry.item.clone())
            });
            self.selected = moved;
        }
        self.show_selected(window, cx);
        self.save(cx);
    }

    fn confirm_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(cx, |entries| {
            for file in entries.review.supported() {
                entries.review.confirm(file);
            }
            entries.refresh();
        });
        self.table.update(cx, TableState::clear_selection);
        self.show_selected(window, cx);
        self.save(cx);
    }

    /// Remembers that the reports have arrived.
    pub(super) fn note_arrivals(&self, cx: &App) -> Result<()> {
        note_arrivals(self.review(cx), &mut self.store.borrow_mut(), self.day)
    }

    fn save(&self, cx: &mut Context<Self>) {
        let result = self
            .store
            .borrow_mut()
            .save_supplier_choices(self.review(cx).choices());
        let result = result.and_then(|()| self.note_arrivals(cx));
        if let Err(error) = result {
            cx.emit(NotSaved(Arc::new(error)));
        }
    }

    fn lists(&self, cx: &mut Context<Self>) -> Div {
        let entries = self.table.read(cx).delegate();
        let shown = entries.tab();
        let supported = entries.review.supported().len();
        let tabs: Vec<_> = Tab::ALL
            .into_iter()
            .enumerate()
            .map(|(index, tab)| {
                let count = entries
                    .review
                    .entries()
                    .iter()
                    .filter(|entry| entry.is_in(tab))
                    .count();
                Button::new(("reports-tab", index))
                    .ghost()
                    .label(format!("{}  {count}", tab_name(tab)))
                    .selected(tab == shown)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_tab(tab, cx)))
            })
            .collect();
        h_flex()
            .gap_3()
            .child(h_flex().flex_1().gap_1().children(tabs))
            .when(supported > 0, |lists| {
                let verb = if supported == 1 { "fits" } else { "fit" };
                lists.child(
                    Button::new("reports-confirm-all")
                        .primary()
                        .label(format!(
                            "Confirm {} that {verb} your figures",
                            text::count(supported, "report")
                        ))
                        .on_click(cx.listener(|this, _, window, cx| this.confirm_all(window, cx))),
                )
            })
            .child(Input::new(&self.search).w(px(260.)).cleanable(true))
    }
}

impl Render for ReportsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().size_full().gap_3().child(self.lists(cx)).child(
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
                        .child(DataTable::new(&self.table).accessibility_label("Cells")),
                )
                .child(
                    div()
                        .id("reports-panel")
                        .h_full()
                        .w(px(330.))
                        .flex_none()
                        .overflow_y_scroll()
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded(cx.theme().radius)
                        .child(self.panel.clone()),
                ),
        )
    }
}
