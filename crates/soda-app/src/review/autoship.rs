//! The page with the autoshipment rows.

mod detail;
mod table;

use std::sync::Arc;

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
use soda_core::{Decision, Quarter, RowKey};

use self::{
    detail::{Decided, Detail, Shown},
    table::Rows,
};
use super::{NotSaved, tab_name};
use crate::{
    app::SharedStore,
    session::{Session, Tab},
    text,
};

/// The page.
pub(crate) struct AutoshipPage {
    store: SharedStore,
    /// Holds the review's state as its data source.
    table: Entity<TableState<Rows>>,
    detail: Entity<Detail>,
    search: Entity<InputState>,
    selected: Option<usize>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<NotSaved> for AutoshipPage {}

impl AutoshipPage {
    /// A page for the query's result.
    pub(super) fn new(
        session: Session,
        store: SharedStore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let detail = cx.new(|cx| Detail::new(session.query(), window, cx));
        let rows = Rows::new(session);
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
            store,
            table,
            detail,
            search,
            selected: None,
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

    pub(super) fn set_quarter(&self, quarter: Quarter, cx: &mut Context<Self>) {
        self.change(cx, |rows| {
            rows.session.set_quarter(quarter);
            rows.refresh();
        });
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
            cx.emit(NotSaved(Arc::new(error)));
        }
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
                Button::new(("review-tab", index))
                    .ghost()
                    .label(format!("{}  {count}", tab_name(tab)))
                    .selected(tab == shown)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_tab(tab, cx)))
            })
            .collect();
        let supported = rows.session.supported();
        h_flex()
            .gap_3()
            .child(h_flex().flex_1().gap_1().children(tabs))
            .when(supported > 0, |lists| {
                lists.child(
                    Button::new("review-confirm-all")
                        .primary()
                        .label(format!(
                            "Confirm {} that fit your figures",
                            text::count(supported, "rule")
                        ))
                        .on_click(cx.listener(|this, _, _, cx| this.confirm_all(cx))),
                )
            })
            .child(Input::new(&self.search).w(px(260.)).cleanable(true))
    }
}

impl Render for AutoshipPage {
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
                        .child(DataTable::new(&self.table).accessibility_label("Rows")),
                )
                .child(
                    div()
                        .id("review-detail")
                        .h_full()
                        .w(px(330.))
                        .flex_none()
                        .overflow_y_scroll()
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded(cx.theme().radius)
                        .child(self.detail.clone()),
                ),
        )
    }
}
