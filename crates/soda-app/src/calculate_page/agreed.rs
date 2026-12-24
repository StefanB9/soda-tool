//! Groups and maximums: which conditions belong together.

mod table;

use gpui_kit::{
    App, AppContext, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    SharedString, Styled, Subscription, Window,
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
use rust_decimal::Decimal;
use soda_core::{Calculated, Total};
use tracing::error;

use self::table::Entries;
use super::CalculatePage;
use crate::{
    calculation::{
        CalculationList,
        agreed::{Agreed, Entry, Form, Kind},
    },
    panel::beside,
    text,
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
            editing.preview = list
                .read(editing.kind, &form)
                .map_or_else(|_| Vec::new(), |agreed| list.preview(&agreed, editing.id));
        }
        cx.notify();
    }

    fn save_agreed(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = &self.agreed.editing else {
            return;
        };
        let (kind, id) = (editing.kind, editing.id);
        match self.list(cx).read(kind, &self.agreed.form(cx)) {
            Ok(agreed) => {
                let saved = {
                    let mut store = self.store.borrow_mut();
                    match &agreed {
                        Agreed::Levels(group) => store.save_group(id, group),
                        Agreed::Maximum(maximum) => store.save_maximum(id, maximum),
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
            }
        };
        self.agreed_changed(removed, cx);
    }

    /// Calculates everything again with what the database has after a change.
    fn agreed_changed(&mut self, result: anyhow::Result<()>, cx: &mut Context<Self>) {
        match result.and_then(|()| self.store.borrow().recorded()) {
            Ok(recorded) => {
                self.change_table(cx, |conditions| {
                    conditions.list.set_recorded(recorded);
                    conditions.refresh();
                });
                let entries = self.list(cx).entries();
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
            .child(beside(table, "agreed-panel", self.agreed_panel(cx), cx))
    }

    fn agreed_panel(&self, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let Some(editing) = &self.agreed.editing else {
            return v_flex().p_4().gap_3().text_color(muted).child(
                "Conditions can share their levels, so that their combined purchases decide, or \
                 pay a maximum together. The app needs to know this once. Select a suggestion to \
                 check and confirm it, or add one.",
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
        };
        let field = |id: &'static str, label: &'static str, input: &Entity<InputState>| {
            v_flex()
                .gap_1()
                .child(div().text_color(muted).child(label))
                .child(div().id(id).test_support().child(Input::new(input)))
        };
        let agreed = &self.agreed;
        let (kind, id) = (editing.kind, editing.id);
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
            .child(div().text_base().child(title))
            .child(div().text_color(muted).child(help))
            .child(field(
                "agreed-conditions",
                "Conditions, with commas between them",
                &agreed.conditions,
            ))
            .child(field("agreed-amounts", amounts, &agreed.amounts))
            .child(field("agreed-currency", "Currency", &agreed.currency))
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

/// What is wrong with Excel's total of the conditions.
fn warnings(editing: &Editing) -> Vec<String> {
    let Some(total) = &editing.total else {
        return Vec::new();
    };
    let row = total.row;
    let mut warnings = Vec::new();
    if total.counts {
        warnings.push(format!(
            "The total in row {row} of \"Combined - Details\" counts on top of its conditions, so \
             Excel counts them twice."
        ));
    }
    let combined = editing
        .preview
        .iter()
        .find_map(|condition| condition.terms.as_ref()?.combined);
    if let Some(combined) = combined {
        for (name, app, excel) in [
            ("purchases", combined.volume, total.volume),
            (
                "purchases of last year",
                combined.last_year,
                total.last_year,
            ),
        ] {
            let differs = |excel: Decimal| (app - excel).abs() > Decimal::new(1, 2);
            if excel.is_some_and(differs) {
                let (app, excel) = (text::amount(app), text::amount_or_dash(excel));
                warnings.push(format!(
                    "The combined {name} are {app}, but Excel's total in row {row} shows {excel}."
                ));
            }
        }
    }
    warnings
}

/// What each condition is worth in Excel and with the agreement.
fn preview(conditions: &[Calculated], cx: &App) -> impl IntoElement {
    let line = |name: String, excel: String, app: String| {
        h_flex()
            .gap_3()
            .child(div().w_40().flex_none().truncate().child(name))
            .child(div().flex_1().min_w_0().text_right().child(excel))
            .child(div().flex_1().min_w_0().text_right().child(app))
    };
    let head = line(
        "Value in €".to_owned(),
        "Excel".to_owned(),
        "With this".to_owned(),
    );
    let lines = conditions.iter().map(|condition| {
        let app = condition.app.as_ref().ok().and_then(|app| app.value);
        let (excel, app) = (
            text::amount_or_dash(condition.excel.value),
            text::amount_or_dash(app),
        );
        let differs = excel != app;
        line(condition.member(), excel, app)
            .when(differs, |line| line.text_color(cx.theme().warning))
    });
    v_flex()
        .id("agreed-preview")
        .test_support()
        .gap_1()
        .child(head.text_color(cx.theme().muted_foreground))
        .children(lines)
}
