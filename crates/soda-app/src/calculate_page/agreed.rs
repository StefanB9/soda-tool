//! Groups and maximums: which conditions belong together.

mod effect;
mod offers;
mod table;

use gpui_kit::{
    App, AppContext, Context, Div, Entity, InteractiveElement, ParentElement, SharedString, Styled,
    Subscription, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{Calculated, Total};
use tracing::error;

use self::{
    effect::{preview, warnings},
    offers::Offered,
    table::Entries,
};
use super::CalculatePage;
use crate::{
    calculation::{
        CalculationList,
        agreed::{Agreed, Entry, Form, Kind},
    },
    panel::beside,
};

/// The agreement in the form.
struct Editing {
    kind: Kind,
    /// Its number in the database, if it is recorded.
    id: Option<i64>,
    /// The workbook's formulas suggest it.
    suggested: bool,
    /// Excel's total of the conditions.
    total: Option<Total>,
    /// Currencies whose rate of last year it needs.
    missing_rates: Vec<String>,
    /// Its conditions with it; empty while the form is not complete.
    preview: Vec<Calculated>,
}

/// The table and the form.
pub(super) struct AgreedPart {
    table: Entity<TableState<Entries>>,
    conditions: Entity<InputState>,
    currency: Entity<InputState>,
    amounts: Entity<InputState>,
    editing: Option<Editing>,
    /// What another year had.
    offered: Offered,
    /// Why the form was not saved.
    problem: Option<SharedString>,
    _subscriptions: [Subscription; 4],
}

impl AgreedPart {
    pub(super) fn new(
        list: &CalculationList,
        window: &mut Window,
        cx: &mut Context<CalculatePage>,
    ) -> Self {
        let table = cx.new(|cx| {
            TableState::new(Entries(list.entries()), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let mut input = || cx.new(|cx| InputState::new(window, cx));
        let [conditions, currency, amounts] = [input(), input(), input()];
        let selected = cx.subscribe_in(&table, window, |page, _, event, window, cx| {
            if let TableEvent::SelectRow(place) = event {
                page.select_agreed(*place, window, cx);
            }
        });
        let changed = [&conditions, &currency, &amounts].map(|input| {
            cx.subscribe(
                input,
                |page: &mut CalculatePage, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        page.preview_agreed(cx);
                    }
                },
            )
        });
        let [first, second, third] = changed;
        Self {
            table,
            conditions,
            currency,
            amounts,
            editing: None,
            offered: Offered::new(list),
            problem: None,
            _subscriptions: [selected, first, second, third],
        }
    }

    fn form(&self, cx: &App) -> Form {
        let text = |input: &Entity<InputState>| input.read(cx).value().to_string();
        Form {
            conditions: text(&self.conditions),
            currency: text(&self.currency),
            amounts: text(&self.amounts),
        }
    }
}

impl CalculatePage {
    /// How many groups and maximums there are.
    pub(super) fn agreed_count(&self, cx: &App) -> usize {
        self.agreed.table.read(cx).delegate().0.len()
    }

    /// Shows a line of the table in the form.
    pub(crate) fn select_agreed(
        &mut self,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entry = self.agreed.table.read(cx).delegate().0.get(place).cloned();
        if let Some(entry) = entry {
            self.edit(entry, window, cx);
        }
    }

    fn edit(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        // A new one starts without conditions.
        let suggested = entry.id.is_none() && !entry.form.conditions.is_empty();
        let Form {
            conditions,
            currency,
            amounts,
        } = entry.form;
        let agreed = &mut self.agreed;
        for (input, text) in [
            (&agreed.conditions, conditions),
            (&agreed.currency, currency),
            (&agreed.amounts, amounts),
        ] {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        agreed.problem = None;
        agreed.editing = Some(Editing {
            kind: entry.kind,
            id: entry.id,
            suggested,
            total: entry.total,
            missing_rates: Vec::new(),
            preview: Vec::new(),
        });
        self.preview_agreed(cx);
    }

    /// Starts an empty form.
    fn add_agreed(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.agreed.table.update(cx, TableState::clear_selection);
        let entry = Entry {
            kind,
            id: None,
            supplier: String::new(),
            form: Form {
                currency: "EUR".to_owned(),
                ..Form::default()
            },
            total: None,
        };
        self.edit(entry, window, cx);
    }

    /// Calculates the conditions in the form with what it says.
    fn preview_agreed(&mut self, cx: &mut Context<Self>) {
        let form = self.agreed.form(cx);
        let list = &self.table.read(cx).delegate().list;
        if let Some(editing) = &mut self.agreed.editing {
            (editing.missing_rates, editing.preview) = list.read(editing.kind, &form).map_or_else(
                |_| (Vec::new(), Vec::new()),
                |agreed| {
                    let missing = list.missing_rates(&agreed);
                    (missing, list.preview(&agreed, editing.id))
                },
            );
        }
        cx.notify();
    }

    fn save_agreed(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = &self.agreed.editing else {
            return;
        };
        let (kind, id) = (editing.kind, editing.id);
        let year = self.list(cx).quarter().year();
        match self.list(cx).read(kind, &self.agreed.form(cx)) {
            Ok(agreed) => {
                let saved = {
                    let mut store = self.store.borrow_mut();
                    match &agreed {
                        Agreed::Levels(group) => store.save_group(year, id, group),
                        Agreed::Maximum(maximum) => store.save_maximum(year, id, maximum),
                        Agreed::Rate(rate) => store.save_rate(rate),
                    }
                };
                self.agreed_changed(saved, cx);
            }
            Err(problem) => {
                self.agreed.problem = Some(problem.into());
                cx.notify();
            }
        }
    }

    fn remove_agreed(&mut self, kind: Kind, id: i64, cx: &mut Context<Self>) {
        let removed = {
            let store = self.store.borrow();
            match kind {
                Kind::Levels => store.remove_group(id),
                Kind::Maximum => store.remove_maximum(id),
                Kind::Rate => store.remove_rate(id),
            }
        };
        self.agreed_changed(removed, cx);
    }

    /// Calculates everything again with what the database has after a change.
    fn agreed_changed(&mut self, result: anyhow::Result<()>, cx: &mut Context<Self>) {
        let year = self.list(cx).quarter().year();
        let read = result.and_then(|()| {
            let store = self.store.borrow();
            Ok((store.recorded(year)?, store.agreement_offers(year)?))
        });
        match read {
            Ok((recorded, offers)) => {
                self.change_table(cx, |conditions| {
                    conditions.list.set_offers(offers);
                    conditions.list.set_recorded(recorded);
                    conditions.refresh();
                });
                let entries = self.list(cx).entries();
                self.agreed.offered = Offered::new(self.list(cx));
                self.agreed.editing = None;
                self.agreed.problem = None;
                self.agreed.table.update(cx, |table, cx| {
                    table.delegate_mut().0 = entries;
                    table.clear_selection(cx);
                    table.refresh(cx);
                });
            }
            Err(error) => {
                error!(error = format!("{error:#}"), "cannot change an agreement");
                self.agreed.problem = Some(format!("{error:#}").into());
                cx.notify();
            }
        }
    }

    /// The table with the form next to it.
    pub(super) fn agreed_view(&self, cx: &Context<Self>) -> Div {
        let add = |id: &'static str, label: &'static str, kind| {
            Button::new(id)
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| this.add_agreed(kind, window, cx)))
        };
        let table = DataTable::new(&self.agreed.table).accessibility_label("Groups and maximums");
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(add("agreed-add-levels", "Add shared levels", Kind::Levels))
                    .child(add("agreed-add-maximum", "Add maximum", Kind::Maximum)),
            )
            .children(self.offers_view(cx))
            .child(beside(table, "agreed-panel", self.agreed_panel(cx), cx))
    }

    fn agreed_panel(&self, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let Some(editing) = &self.agreed.editing else {
            return v_flex().p_4().gap_3().text_color(muted).child(
                "Conditions can share their levels, so that their combined purchases decide, or \
                 pay a maximum together. The app needs to know this once. Select a suggestion to \
                 check and confirm it, or add one. A missing rate is asked for in the same list.",
            );
        };
        let (title, help, amounts) = match editing.kind {
            Kind::Levels => (
                "Shared levels",
                "The combined purchases of these conditions decide which level they all reach.",
                "Where the levels start, such as 1,000,000; 2,000,000 or 5%; 10%",
            ),
            Kind::Maximum => (
                "Maximum",
                "These conditions together never count more than this in a year.",
                "Maximum for the year, such as 230,000",
            ),
            Kind::Rate => (
                "Last year's rate",
                "Combined purchases of last year are converted with it, so that a change of the \
                 exchange rate does not look like growth.",
                "Units per euro, such as 1.23456",
            ),
        };
        let field = |id: &'static str, label: &'static str, input: &Entity<InputState>| {
            v_flex()
                .gap_1()
                .child(div().text_color(muted).child(label))
                .child(div().id(id).test_support().child(Input::new(input)))
        };
        let agreed = &self.agreed;
        let (kind, id) = (editing.kind, editing.id);
        let rate = kind == Kind::Rate;
        let save = Button::new("agreed-save")
            .primary()
            .label(if editing.suggested { "Confirm" } else { "Save" })
            .on_click(cx.listener(|this, _, _, cx| this.save_agreed(cx)));
        let remove = id.map(|id| {
            Button::new("agreed-remove")
                .label("Remove")
                .on_click(cx.listener(move |this, _, _, cx| this.remove_agreed(kind, id, cx)))
        });
        v_flex()
            .p_4()
            .gap_3()
            .child(div().text_base().child(if rate {
                let currency = agreed.currency.read(cx).value();
                format!("Rate of {currency} in {}", self.list(cx).last_year())
            } else {
                title.to_owned()
            }))
            .child(div().text_color(muted).child(help))
            .when(!rate, |panel| {
                panel.child(field(
                    "agreed-conditions",
                    "Conditions, with commas between them",
                    &agreed.conditions,
                ))
            })
            .child(field("agreed-amounts", amounts, &agreed.amounts))
            .when(!rate, |panel| {
                panel.child(field("agreed-currency", "Currency", &agreed.currency))
            })
            .children(agreed.problem.clone().map(|problem| {
                div()
                    .id("agreed-problem")
                    .test_support()
                    .text_color(cx.theme().danger)
                    .child(problem)
            }))
            .child(h_flex().gap_2().child(save).children(remove))
            .children(
                warnings(editing)
                    .into_iter()
                    .map(|warning| div().text_color(cx.theme().warning).child(warning)),
            )
            .when(!editing.preview.is_empty(), |panel| {
                panel.child(preview(&editing.preview, cx))
            })
    }
}
