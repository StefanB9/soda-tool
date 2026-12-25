//! Adjustments, those of the closing before, and the accounts.

use gpui_kit::{
    App, AppContext, Context, Div, Entity, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{Accounts, Adjustment, Counts, OutputKind};

use super::{AccrualsPage, Message, table};
use crate::{
    accruals::{AccrualList, typed_amount},
    outputs::words,
    text,
};

/// Where the user types an adjustment and the accounts.
pub(super) struct Form {
    companies: Vec<String>,
    company: usize,
    kind: OutputKind,
    counts: Counts,
    supplier: Entity<InputState>,
    amount: Entity<InputState>,
    reason: Entity<InputState>,
    reductions: Entity<InputState>,
    services: Entity<InputState>,
}

impl Form {
    pub(super) fn new(
        list: &AccrualList,
        window: &mut Window,
        cx: &mut Context<AccrualsPage>,
    ) -> Self {
        let mut input =
            |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        Self {
            companies: list.companies(),
            company: 0,
            kind: OutputKind::PriceReduction,
            counts: Counts {
                ifrs: true,
                hgb: true,
            },
            supplier: input("Supplier, if any"),
            amount: input("Euros, such as -1500.50"),
            reason: input("Why is it needed?"),
            reductions: input("Account"),
            services: input("Account"),
        }
    }

    pub(super) fn reason(&self) -> &Entity<InputState> {
        &self.reason
    }

    pub(super) fn set_accounts(&self, accounts: &Accounts, window: &mut Window, cx: &mut App) {
        for (input, account) in [
            (&self.reductions, &accounts.price_reduction),
            (&self.services, &accounts.service),
        ] {
            input.update(cx, |input, cx| input.set_value(account.clone(), window, cx));
        }
    }
}

fn typed(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().trim().to_owned()
}

impl AccrualsPage {
    fn save_accounts(&mut self, cx: &mut Context<Self>) {
        let accounts = Accounts {
            price_reduction: typed(&self.form.reductions, cx),
            service: typed(&self.form.services, cx),
        };
        let saved = self.store.borrow().save_accrual_accounts(&accounts);
        match saved {
            Ok(()) => {
                let text = "The accounts are saved on this computer.";
                self.message = Some(Message::Note(text.into()));
                cx.notify();
            }
            Err(error) => self.fail(&error, cx),
        }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = &self.form;
        let Some(company) = form.companies.get(form.company).cloned() else {
            return;
        };
        let Some(amount) = typed_amount(&form.amount.read(cx).value()) else {
            let text = "Type the amount in euros without thousands separators, such as -1500.50.";
            self.message = Some(Message::Error(text.into()));
            return cx.notify();
        };
        let adjustment = Adjustment {
            id: 0,
            company,
            kind: form.kind,
            supplier: typed(&form.supplier, cx),
            amount,
            counts: form.counts,
            reason: typed(&form.reason, cx),
        };
        let month = self.list(cx).month();
        let saved = self.store.borrow().add_adjustment(month, &adjustment);
        if saved.is_ok() {
            for input in [&form.supplier, &form.amount, &form.reason] {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
        self.message = None;
        self.saved(saved, cx);
    }

    /// Says whether an adjustment of the closing before still applies.
    fn answer(&mut self, adjustment: &Adjustment, applies: bool, cx: &mut Context<Self>) {
        let month = self.list(cx).month();
        let store = self.store.borrow();
        let saved = store.answer_adjustment(month, adjustment, applies);
        drop(store);
        self.saved(saved, cx);
    }

    fn remove(&mut self, id: i64, cx: &mut Context<Self>) {
        let removed = self.store.borrow().remove_adjustment(id);
        self.saved(removed, cx);
    }

    pub(super) fn adjustments_view(&self, cx: &mut Context<Self>) -> Div {
        let list = self.list(cx);
        let earlier: Vec<_> = list
            .unanswered()
            .iter()
            .map(|one| {
                let answer = |id: &str, label: &'static str, applies: bool| {
                    let one = one.clone();
                    Button::new(SharedString::from(format!("{id}-{}", one.id)))
                        .label(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.answer(&one, applies, cx);
                        }))
                };
                card(one, cx)
                    .child(answer("accruals-keep", "Still applies", true))
                    .child(answer("accruals-drop", "No longer applies", false))
            })
            .collect();
        let own: Vec<_> = list
            .adjustments()
            .iter()
            .map(|one| {
                let id = one.id;
                card(one, cx).child(
                    Button::new(SharedString::from(format!("accruals-remove-{id}")))
                        .label("Remove")
                        .on_click(cx.listener(move |this, _, _, cx| this.remove(id, cx))),
                )
            })
            .collect();
        let muted = cx.theme().muted_foreground;
        let heading = |text: &'static str| div().text_color(muted).child(text);
        let none = own.is_empty() && earlier.is_empty();
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_4()
            .child(self.accounts(cx))
            .child(self.new_adjustment(cx))
            .child(
                v_flex()
                    .id("accruals-adjustments")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_2()
                    .when(!earlier.is_empty(), |list| {
                        list.child(heading("From the closing before: does it still apply?"))
                    })
                    .children(earlier)
                    .when(!own.is_empty(), |list| {
                        list.child(heading("In this closing"))
                    })
                    .children(own)
                    .when(none, |list| list.child(heading("No adjustments"))),
            )
    }

    fn accounts(&self, cx: &mut Context<Self>) -> Div {
        let field = |id: &'static str, label: &'static str, input: &Entity<InputState>| {
            v_flex()
                .gap_1()
                .child(div().text_color(cx.theme().muted_foreground).child(label))
                .child(div().id(id).test_support().w_48().child(Input::new(input)))
        };
        h_flex()
            .gap_3()
            .items_end()
            .child(field(
                "accruals-account-reductions",
                "Account for price reductions",
                &self.form.reductions,
            ))
            .child(field(
                "accruals-account-services",
                "Account for services",
                &self.form.services,
            ))
            .child(
                Button::new("accruals-save-accounts")
                    .label("Save accounts")
                    .on_click(cx.listener(|this, _, _, cx| this.save_accounts(cx))),
            )
    }

    fn new_adjustment(&self, cx: &mut Context<Self>) -> Div {
        let form = &self.form;
        let companies: Vec<_> = form
            .companies
            .iter()
            .enumerate()
            .map(|(index, company)| {
                Button::new(("accruals-company", index))
                    .label(company.clone())
                    .selected(index == form.company)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.form.company = index;
                        cx.notify();
                    }))
            })
            .collect();
        let kinds: Vec<_> = [OutputKind::PriceReduction, OutputKind::Service]
            .into_iter()
            .enumerate()
            .map(|(index, kind)| {
                Button::new(("accruals-kind", index))
                    .label(words::kind(kind))
                    .selected(kind == form.kind)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.form.kind = kind;
                        cx.notify();
                    }))
            })
            .collect();
        let field = |id: &'static str, input: &Entity<InputState>| {
            div().id(id).test_support().child(Input::new(input))
        };
        let incomplete = typed(&form.reason, cx).is_empty() || form.counts == Counts::default();
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_3()
                    .child(h_flex().gap_1().children(companies))
                    .child(h_flex().gap_1().children(kinds))
                    .child(
                        Checkbox::new("accruals-new-ifrs")
                            .label("IFRS")
                            .checked(form.counts.ifrs)
                            .on_change(cx.listener(|this, ticked: &bool, _, cx| {
                                this.form.counts.ifrs = *ticked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("accruals-new-hgb")
                            .label("HGB")
                            .checked(form.counts.hgb)
                            .on_change(cx.listener(|this, ticked: &bool, _, cx| {
                                this.form.counts.hgb = *ticked;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(field("accruals-amount", &form.amount).w_56())
                    .child(field("accruals-supplier", &form.supplier).w_56())
                    .child(field("accruals-reason", &form.reason).flex_1())
                    .child(
                        Button::new("accruals-add")
                            .primary()
                            .label("Add adjustment")
                            .disabled(incomplete)
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
            )
    }
}

/// An adjustment, with room for buttons.
fn card(one: &Adjustment, cx: &App) -> Div {
    let mut about = vec![
        one.company.clone(),
        words::kind(one.kind).to_owned(),
        table::counts(one.counts).to_owned(),
    ];
    if !one.supplier.is_empty() {
        about.push(one.supplier.clone());
    }
    h_flex()
        .gap_3()
        .p_3()
        .border_1()
        .border_color(cx.theme().border)
        .rounded(cx.theme().radius)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(format!("{} EUR · {}", text::amount(one.amount), one.reason))
                .child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(about.join(" · ")),
                ),
        )
}
