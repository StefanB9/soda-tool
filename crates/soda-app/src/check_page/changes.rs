//! What changed since an earlier copy.

mod table;

use gpui_kit::{
    App, AppContext, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme,
        alert::Alert,
        h_flex,
        searchable_list::SearchableListItem,
        select::{SearchableVec, Select, SelectEvent, SelectState},
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{Difference, Shown};
use soda_store::CheckedCopy;
use tracing::error;

use self::table::Differences;
use super::beside;
use crate::{
    app::SharedStore,
    changes::{Changes, copy_name, shown, summary, title},
};

/// A copy to compare with.
#[derive(Debug, Clone)]
struct Choice {
    title: SharedString,
    id: i64,
}

impl SearchableListItem for Choice {
    type Value = i64;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &i64 {
        &self.id
    }
}

/// The view.
pub(super) struct ChangesView {
    store: SharedStore,
    /// Holds the changes as its data source.
    table: Entity<TableState<Differences>>,
    copy: Entity<SelectState<SearchableVec<Choice>>>,
    selected: Option<usize>,
    error: Option<SharedString>,
    _subscriptions: [Subscription; 2],
}

impl ChangesView {
    /// Compares with the copy checked last.
    pub(super) fn new(
        changes: Changes,
        store: &SharedStore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let choices: Vec<Choice> = changes
            .others()
            .iter()
            .map(|copy| Choice {
                title: copy_name(copy).into(),
                id: copy.id,
            })
            .collect();
        let latest = choices.first().map(|choice| choice.id);
        let copy = cx.new(|cx| {
            let mut state =
                SelectState::new(SearchableVec::new(choices), None, window, cx).searchable(true);
            if let Some(latest) = latest {
                state.set_selected_value(&latest, window, cx);
            }
            state
        });
        let table = cx.new(|cx| {
            TableState::new(Differences::new(changes), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let subscriptions = [
            cx.subscribe(&table, |this, _, event, cx| {
                if let TableEvent::SelectRow(place) = event {
                    this.selected = Some(*place);
                    cx.notify();
                }
            }),
            cx.subscribe(&copy, |this, _, event, cx| {
                if let SelectEvent::Confirm(Some(id)) = event {
                    this.compare(*id, cx);
                }
            }),
        ];
        let mut view = Self {
            store: store.clone(),
            table,
            copy,
            selected: None,
            error: None,
            _subscriptions: subscriptions,
        };
        if let Some(latest) = latest {
            view.compare(latest, cx);
        }
        view
    }

    /// How many differences there are.
    pub(super) fn count(&self, cx: &App) -> usize {
        self.changes(cx).differences().len()
    }

    fn changes<'a>(&self, cx: &'a App) -> &'a Changes {
        &self.table.read(cx).delegate().changes
    }

    /// Compares with the copy that has this number.
    pub(super) fn compare(&mut self, id: i64, cx: &mut Context<Self>) {
        let is_chosen = |copy: &&CheckedCopy| copy.id == id;
        let Some(copy) = self.changes(cx).others().iter().find(is_chosen).cloned() else {
            return;
        };
        let old = self.store.borrow().snapshot(&copy);
        self.selected = None;
        self.error = None;
        // Changes since another copy must not stay under this copy's name.
        let old = old.map_err(|error| {
            error!(error = format!("{error:#}"), "cannot compare the copies");
            self.error = Some(format!("{error:#}").into());
        });
        self.table.update(cx, |table, cx| {
            table.delegate_mut().compare(old.ok().as_ref());
            table.clear_selection(cx);
            table.refresh(cx);
        });
        cx.notify();
    }

    fn panel(&self, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        let difference = self
            .selected
            .and_then(|place| self.changes(cx).differences().get(place));
        let Some(difference) = difference else {
            return v_flex()
                .p_4()
                .text_color(muted)
                .child("Select a change to see the figures before and after.");
        };
        v_flex()
            .p_4()
            .gap_3()
            .child(div().text_base().child(title(difference)))
            .child(div().text_color(muted).child(summary(difference)))
            .when(difference.earlier_quarter, |panel| {
                panel.child(
                    div()
                        .text_color(cx.theme().warning)
                        .child("A figure of an earlier quarter changed."),
                )
            })
            .child(fields(difference, cx))
    }
}

/// The figures before and after.
fn fields(difference: &Difference, cx: &App) -> impl IntoElement {
    let line = |name: String, before: String, after: String| {
        h_flex()
            .gap_3()
            .items_start()
            .child(div().w_24().flex_none().child(name))
            .child(div().flex_1().min_w_0().text_right().child(before))
            .child(div().flex_1().min_w_0().text_right().child(after))
    };
    let head = line(String::new(), "Before".to_owned(), "Now".to_owned());
    let lines = difference
        .fields
        .iter()
        .map(|(field, before, after): &(_, Shown, Shown)| {
            line(field.to_string(), shown(before), shown(after))
        });
    v_flex()
        .id("change-fields")
        .test_support()
        .gap_2()
        .child(head.text_color(cx.theme().muted_foreground))
        .children(lines)
}

impl Render for ChangesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let view = v_flex().flex_1().min_h_0().gap_3();
        if self.changes(cx).others().is_empty() {
            return view.child(
                div()
                    .id("changes-first")
                    .test_support()
                    .p_4()
                    .text_color(muted)
                    .child(
                        "No copy with other figures was checked yet. This one is remembered: \
                         check a later copy to see what changed.",
                    ),
            );
        }
        let error = self.error.clone().map(|error| {
            div()
                .id("changes-error")
                .test_support()
                .child(Alert::error("changes-error-text", error))
        });
        let copy = Select::new(&self.copy)
            .id("changes-copy-choice")
            .placeholder("Choose")
            .search_placeholder("Search")
            .accessibility_label("Compare with");
        let table = DataTable::new(&self.table).accessibility_label("Changes");
        view.children(error)
            .child(
                h_flex()
                    .id("changes-copy")
                    .test_support()
                    .gap_3()
                    .child(div().flex_none().text_color(muted).child("Compare with"))
                    .child(div().w_128().child(copy)),
            )
            .child(beside(table, "changes-panel", self.panel(cx), cx))
    }
}
