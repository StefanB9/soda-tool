//! The calculate page: every condition calculated again, next to Excel.

mod agreed;
mod table;

use std::path::PathBuf;

use anyhow::Result;
use gpui_kit::{
    App, AppContext, Context, Div, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Selectable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex,
        input::{InputEvent, InputState},
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::Calculated;
use tracing::error;

use self::{agreed::AgreedPart, table::Conditions};
use crate::{
    app::{SharedStore, Today},
    calculation::{
        CalculationList, CalculationTab,
        words::{StepLine, explanation, reason, steps, taken, terms},
    },
    files::{self, CalculatedBook},
    findings::Standing,
    panel::{beside, decision},
    review::Closed,
    text,
};

/// The page.
pub(crate) struct CalculatePage {
    path: PathBuf,
    store: SharedStore,
    today: Today,
    /// Holds the conditions as its data source.
    table: Entity<TableState<Conditions>>,
    /// Why the user accepts the selected difference.
    reason: Entity<InputState>,
    selected: Option<usize>,
    agreed: AgreedPart,
    /// True if the groups and maximums are shown instead of the conditions.
    shows_agreed: bool,
    error: Option<SharedString>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<Closed> for CalculatePage {}

impl CalculatePage {
    /// The conditions of a workbook.
    pub(crate) fn new(
        book: CalculatedBook,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let quarter = book.calculation.quarter.unwrap_or(today.quarter);
        let saved = {
            let (store, year) = (store.borrow(), quarter.year());
            let read = || {
                anyhow::Ok((
                    store.accepted()?,
                    store.recorded(year)?,
                    store.agreement_offers(year)?,
                ))
            };
            read()
        };
        let ((accepted, recorded, offers), error) = match saved {
            Ok(saved) => (saved, None),
            Err(error) => (Default::default(), Some(format!("{error:#}").into())),
        };
        let mut list = CalculationList::new(book.calculation, quarter, accepted, recorded);
        list.set_offers(offers);
        let agreed = AgreedPart::new(&list, window, cx);
        let table = cx.new(|cx| {
            TableState::new(Conditions::new(list), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let reason = cx.new(|cx| InputState::new(window, cx).placeholder("Why is this fine?"));
        let subscriptions = [
            cx.subscribe_in(&table, window, |this, table, event, window, cx| {
                if let TableEvent::SelectRow(place) = event
                    && let Some(index) = table.read(cx).delegate().at(*place)
                {
                    this.select(index, window, cx);
                }
            }),
            // The button depends on the text.
            cx.subscribe(&reason, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        Self {
            path: book.path,
            store: store.clone(),
            today,
            table,
            reason,
            selected: None,
            agreed,
            shows_agreed: false,
            error,
            _subscriptions: subscriptions,
        }
    }

    fn list<'a>(&self, cx: &'a App) -> &'a CalculationList {
        &self.table.read(cx).delegate().list
    }

    /// The position of the condition shown at `place`.
    #[cfg(test)]
    pub(crate) fn at(&self, place: usize, cx: &App) -> Option<usize> {
        self.table.read(cx).delegate().at(place)
    }

    /// Shows a condition, with the reason it was accepted for before.
    pub(crate) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(index);
        let list = self.list(cx);
        let reason = match list.get(index).map(|condition| list.standing(condition)) {
            Some(Standing::Before(old) | Standing::Worse(old) | Standing::Accepted(old)) => {
                old.reason.clone()
            }
            Some(Standing::New) | None => String::new(),
        };
        self.reason
            .update(cx, |input, cx| input.set_value(reason, window, cx));
        cx.notify();
    }

    /// Shows a list of conditions.
    fn show_tab(&mut self, tab: CalculationTab, cx: &mut Context<Self>) {
        self.shows_agreed = false;
        self.change_table(cx, |conditions| conditions.set_tab(tab));
    }

    /// Changes what the table shows; nothing stays selected.
    fn change_table(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Conditions)) {
        self.selected = None;
        self.table.update(cx, |table, cx| {
            change(table.delegate_mut());
            table.clear_selection(cx);
            table.refresh(cx);
        });
        cx.notify();
    }

    fn accept(&mut self, index: usize, cx: &mut Context<Self>) {
        let reason = self.reason.read(cx).value();
        let accepted = self.list(cx).acceptance(index, &reason, self.today.day);
        if let Some(accepted) = accepted {
            let saved = self.store.borrow_mut().accept(&accepted);
            self.changed(saved, cx);
        }
    }

    fn undo(&mut self, index: usize, cx: &mut Context<Self>) {
        let list = self.list(cx);
        let Some(key) = list.get(index).map(|condition| condition.acceptance().key) else {
            return;
        };
        let undone = self.store.borrow().undo_accepted(list.quarter(), &key);
        self.changed(undone, cx);
    }

    /// Shows what the database has after a change.
    fn changed(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        match result.and_then(|()| self.store.borrow().accepted()) {
            Ok(accepted) => {
                self.error = None;
                self.change_table(cx, |conditions| {
                    conditions.list.set_accepted(accepted);
                    conditions.refresh();
                });
            }
            Err(error) => {
                error!(error = format!("{error:#}"), "the calculate page failed");
                self.error = Some(format!("{error:#}").into());
                cx.notify();
            }
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let conditions = self.table.read(cx).delegate();
        let shown = conditions.tab();
        let quarter = text::quarter(conditions.list.quarter());
        let tabs: Vec<_> = CalculationTab::ALL
            .into_iter()
            .enumerate()
            .map(|(index, tab)| {
                let name = match tab {
                    CalculationTab::Different => "Different",
                    CalculationTab::Unclear => "Cannot be calculated",
                    CalculationTab::Accepted => "Accepted",
                    CalculationTab::Same => "Same as Excel",
                };
                let count = conditions.list.shown(tab).len();
                Button::new(("calculate-tab", index))
                    .ghost()
                    .label(format!("{name}  {count}"))
                    .selected(tab == shown && !self.shows_agreed)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_tab(tab, cx)))
            })
            .collect();
        let agreed = Button::new("calculate-agreed")
            .ghost()
            .label(format!("Groups and maximums  {}", self.agreed_count(cx)))
            .selected(self.shows_agreed)
            .on_click(cx.listener(|this, _, _, cx| {
                this.shows_agreed = true;
                cx.notify();
            }));
        h_flex()
            .gap_4()
            .child(
                Button::new("calculate-back")
                    .ghost()
                    .label("← Files")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
            )
            .child(h_flex().gap_1().children(tabs).child(agreed))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{quarter} · {}", files::file_name(&self.path))),
            )
    }

    fn panel(&self, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let list = self.list(cx);
        let Some((index, condition)) = self
            .selected
            .and_then(|index| Some((index, list.get(index)?)))
        else {
            return v_flex()
                .p_4()
                .text_color(muted)
                .child("Select a condition to see how it is calculated.");
        };
        let title = if condition.id.is_empty() {
            condition.supplier.clone()
        } else {
            format!("{} · {}", condition.id, condition.supplier)
        };
        let differs = condition.differs();
        v_flex()
            .p_4()
            .gap_3()
            .child(div().text_base().child(title))
            .child(div().text_color(muted).child(condition.description.clone()))
            .when(differs, |panel| panel.child(reason(condition)))
            .child(div().text_color(muted).child(explanation(condition)))
            .when(differs, |panel| {
                panel.child(decision(
                    list.standing(condition),
                    list.quarter(),
                    &self.reason,
                    cx.listener(move |this, _, _, cx| this.accept(index, cx)),
                    cx.listener(move |this, _, _, cx| this.undo(index, cx)),
                    cx,
                ))
            })
            .child(calculation(condition, cx))
    }
}

/// The steps with both results, and the terms they follow from.
fn calculation(condition: &Calculated, cx: &App) -> Div {
    let theme = cx.theme();
    let line = |name: String, app: String, excel: String| {
        h_flex()
            .gap_3()
            .items_start()
            .child(div().w_40().flex_none().child(name))
            .child(div().flex_1().min_w_0().text_right().child(excel))
            .child(div().flex_1().min_w_0().text_right().child(app))
    };
    let head = line(
        format!("In {}", condition.currency),
        "App".to_owned(),
        "Excel".to_owned(),
    );
    let lines = steps(condition)
        .into_iter()
        .map(|StepLine { name, app, excel }| {
            let differs = app != excel;
            line(name, app, excel).when(differs, |line| line.text_color(theme.warning))
        });
    v_flex()
        .gap_3()
        .child(
            v_flex()
                .id("calculate-steps")
                .test_support()
                .gap_1()
                .child(head.text_color(theme.muted_foreground))
                .children(lines),
        )
        .children(taken(condition).map(|taken| div().text_color(theme.warning).child(taken)))
        .children(condition.terms.as_ref().map(|found| {
            v_flex()
                .gap_1()
                .text_color(theme.muted_foreground)
                .children(terms(found))
        }))
}

impl Render for CalculatePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = self.error.clone().map(|error| {
            div()
                .id("calculate-error")
                .test_support()
                .child(Alert::error("calculate-error-text", error))
        });
        let table = DataTable::new(&self.table).accessibility_label("Conditions");
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(self.header(cx))
            .children(error)
            .children(self.offers_note(cx))
            .child(if self.shows_agreed {
                self.agreed_view(cx)
            } else {
                beside(table, "calculate-panel", self.panel(cx), cx)
            })
    }
}
