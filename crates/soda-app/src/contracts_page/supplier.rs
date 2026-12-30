//! The supplier that a contract is compared with.

use gpui_kit::{
    AppContext, Context, Div, Entity, InteractiveElement, ParentElement, Styled, Subscription,
    Window,
    base::TestSupportExt,
    component::{
        ActiveTheme,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        select::{Select, SelectEvent},
    },
    div,
};
use soda_core::{Contract, Once};

use super::{Choice, ChoiceState, ContractsPage};
use crate::{
    contracts::{ContractList, Supplier},
    text,
};

/// Similar names that are shown; the list has the others.
const MOST_LIKE: usize = 5;

/// The field for a new supplier's name.
pub(super) struct NewSupplier {
    name: Entity<InputState>,
    _changed: Subscription,
}

impl ContractsPage {
    pub(super) fn supplier_choice(
        list: &ContractList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (ChoiceState, Subscription) {
        let choice = |name: &str, note: &str| Choice {
            title: format!("{name}{note}").into(),
            value: name.to_owned(),
        };
        let book = list.book();
        let own = book.suppliers().into_iter().map(|name| choice(name, ""));
        let others = book.others().iter();
        let others = others.map(|name| choice(name, " · no conditions yet"));
        let mut choices: Vec<Choice> = own.chain(others).collect();
        let chosen = list.supplier().name().map(str::to_owned);
        let is_known = |name: &String| choices.iter().any(|choice| choice.value == *name);
        if let Some(name) = chosen.as_ref().filter(|name| !is_known(name)) {
            choices.push(choice(name, " · new"));
        }
        choices.sort_by_key(|choice| choice.value.to_lowercase());
        let state = Self::choice(choices, chosen, window, cx);
        let subscription = cx.subscribe_in(&state, window, |this, _, event, window, cx| {
            if let SelectEvent::Confirm(Some(name)) = event {
                this.set_supplier(name, window, cx);
            }
        });
        (state, subscription)
    }

    /// Offers the suppliers for the contract shown now.
    pub(super) fn renew_supplier(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.list(cx).clone();
        (self.supplier, self.supplier_chosen) = Self::supplier_choice(&list, window, cx);
        self.new_supplier = None;
    }

    /// Remembers the supplier of the contract shown.
    pub(crate) fn set_supplier(
        &mut self,
        supplier: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.list(cx).contract_name().map(str::to_owned) else {
            return;
        };
        let saved = self.store.borrow().save_contract_supplier(&name, supplier);
        self.changed(saved, cx);
        self.renew_supplier(window, cx);
    }

    /// Asks for a new supplier's name; often the contract has it.
    fn name_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let contract = self.list(cx).contract();
        let named = contract.and_then(|contract| contract.supplier.clone());
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Name in the workbook")
                .default_value(named.unwrap_or_default())
        });
        // The names that are like it depend on the text.
        let changed = cx.subscribe(&name, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        self.new_supplier = Some(NewSupplier {
            name,
            _changed: changed,
        });
        cx.notify();
    }

    fn use_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new) = &self.new_supplier else {
            return;
        };
        let name = new.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        // Another spelling would be a second supplier.
        let spelled = self.list(cx).book().supplier_spelled(&name);
        let name = spelled.map_or(name.clone(), str::to_owned);
        self.set_supplier(&name, window, cx);
    }

    /// The name of a new supplier and the suppliers it could be.
    pub(super) fn new_supplier_line(&self, cx: &mut Context<Self>) -> Option<Div> {
        let new = self.new_supplier.as_ref()?;
        let warning = cx.theme().warning;
        let name = new.name.read(cx).value().trim().to_owned();
        let book = self.list(cx).book();
        let note = if let Some(spelled) = book.supplier_spelled(&name) {
            Some(format!(
                "The workbook has it as \"{spelled}\". That name is used."
            ))
        } else {
            let like = book.suppliers_like(&name);
            let shown: Vec<&str> = like.iter().copied().take(MOST_LIKE).collect();
            let more = like.len() - shown.len();
            let more = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            (!shown.is_empty()).then(|| {
                format!(
                    "Is it one of these? {}{more}. Then choose it in the list.",
                    shown.join(", ")
                )
            })
        };
        let note = note.map(|note| {
            div()
                .id("contracts-like")
                .test_support()
                .text_color(warning)
                .child(note)
        });
        let field = div()
            .id("contracts-new-name")
            .test_support()
            .w_64()
            .child(Input::new(&new.name));
        let take = Button::new("contracts-new-use")
            .primary()
            .label("Use this name")
            .on_click(cx.listener(|this, _, window, cx| this.use_new(window, cx)));
        let cancel = Button::new("contracts-new-cancel")
            .ghost()
            .label("Cancel")
            .on_click(cx.listener(|this, _, _, cx| {
                this.new_supplier = None;
                cx.notify();
            }));
        let line = h_flex().flex_wrap().gap_3().child("New supplier");
        Some(line.child(field).child(take).child(cancel).children(note))
    }

    #[cfg(test)]
    pub(crate) fn write_new_name(&self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(new) = &self.new_supplier {
            let name = name.to_owned();
            new.name
                .update(cx, |input, cx| input.set_value(name, window, cx));
        }
    }

    #[cfg(test)]
    pub(crate) fn supplier_name(&self, cx: &gpui_kit::App) -> Option<String> {
        self.list(cx).supplier().name().map(str::to_owned)
    }

    /// Says why everything is new.
    pub(super) fn no_rows_line(&self, cx: &Context<Self>) -> Option<Div> {
        let list = self.list(cx);
        let name = list.supplier().name()?;
        if !list.supplier_rows().is_empty() {
            return None;
        }
        let text = format!(
            "{name} has no conditions in the workbook yet: everything in the contract is new."
        );
        let muted = cx.theme().muted_foreground;
        let line = div().id("contracts-no-rows").test_support();
        Some(div().child(line.text_color(muted).child(text)))
    }

    /// Who the contract is with and how long it is valid.
    pub(super) fn contract_line(&self, contract: &Contract, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted, warning) = (theme.muted_foreground, theme.warning);
        let supplier = self.list(cx).supplier().clone();
        let named = contract.supplier.as_deref().unwrap_or("no known name");
        let choice = Select::new(&self.supplier)
            .id("contracts-supplier-choice")
            .placeholder("Choose the supplier")
            .search_placeholder("Search")
            .accessibility_label("Supplier in the workbook");
        let confirm = match supplier {
            Supplier::Suggested(name) => Some(
                Button::new("contracts-confirm")
                    .primary()
                    .label("Yes, this supplier")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_supplier(&name, window, cx);
                    })),
            ),
            Supplier::Unknown | Supplier::Chosen(_) => None,
        };
        let term = term(contract);
        let mut dates = contract.terms.iter().filter_map(|own| own.once.as_ref());
        let is_corrected = dates.any(Once::is_corrected);
        let color = if contract.until.is_some() && !is_corrected {
            muted
        } else {
            warning
        };
        h_flex()
            .gap_3()
            .child(
                div()
                    .text_color(muted)
                    .child(format!("Contract with {named}")),
            )
            .child(
                div()
                    .id("contracts-supplier")
                    .test_support()
                    .w_64()
                    .child(choice),
            )
            .children(confirm)
            .children(self.new_supplier.is_none().then(|| {
                Button::new("contracts-new-supplier")
                    .ghost()
                    .label("New supplier…")
                    .on_click(cx.listener(|this, _, window, cx| this.name_new(window, cx)))
            }))
            .child(div().flex_1().truncate().text_color(color).child(term))
    }
}

/// What a supplementary agreement is and when it is invoiced; `None` if its
/// conditions have no invoice dates.
fn agreement(contract: &Contract, name: &str) -> Option<String> {
    let dates: Vec<&Once> = contract
        .terms
        .iter()
        .filter_map(|own| own.once.as_ref())
        .collect();
    if dates.is_empty() {
        return None;
    }
    let corrected = dates.iter().find(|own| own.is_corrected());
    if let Some((own, due)) = corrected.and_then(|own| Some((own, own.due?))) {
        return Some(format!(
            "{name}: {} does not exist, so {} is suggested",
            own.date,
            text::day(due)
        ));
    }
    let days: Option<Vec<String>> = dates.iter().map(|own| own.due.map(text::day)).collect();
    Some(match days {
        Some(days) => format!("{name}, invoiced on {}", days.join(", ")),
        None => format!("{name}: its invoice date cannot be read. Check it yourself."),
    })
}

/// How long a contract is valid.
fn term(contract: &Contract) -> String {
    let name = contract.supplement.as_ref().map(|own| match &own.number {
        Some(number) => format!("Supplementary agreement No. {number}"),
        None => "Supplementary agreement".to_owned(),
    });
    if let Some(text) = name.as_ref().and_then(|name| agreement(contract, name)) {
        return text;
    }
    let name = name.map_or_else(String::new, |name| format!("{name}, "));
    let (Some(from), Some(until)) = (contract.from, contract.until) else {
        return format!("{name}Its term cannot be read. Check it yourself.");
    };
    let extended = if contract.extended {
        "extended every year"
    } else {
        "not extended"
    };
    format!(
        "{name}{} to {}, {extended}",
        text::day(from),
        text::day(until)
    )
}
