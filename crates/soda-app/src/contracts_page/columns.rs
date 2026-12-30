//! The columns that a condition's value counts for.

use std::collections::BTreeSet;

use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
};
use soda_core::ContractCondition;

use super::ContractsPage;
use crate::contracts::ContractItem;

impl ContractsPage {
    /// Shows the columns of a condition's value and lets the user change them.
    pub(super) fn columns_part(
        &self,
        condition: &ContractCondition,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let list = self.list(cx);
        let columns = list.contract()?.columns();
        let own = &condition.term.columns;
        if columns.len() < 2 || own.key.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let buttons = columns.into_iter().enumerate().map(|(place, label)| {
            let is_chosen = own.labels.contains(label);
            let mut labels = own.labels.clone();
            if !labels.remove(label) {
                labels.insert(label.to_owned());
            }
            let key = own.key.clone();
            Button::new(("contracts-column", place))
                .small()
                .label(label.to_owned())
                .selected(is_chosen)
                // It has to be for something.
                .disabled(labels.is_empty())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.save_columns(&key, &labels, window, cx);
                }))
        });
        let key = own.key.clone();
        let again = list.has_own_columns(condition).then(|| {
            Button::new("contracts-columns-again")
                .ghost()
                .small()
                .label("Let the app decide")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.save_columns(&key, &BTreeSet::new(), window, cx);
                }))
        });
        let unsure = own.unsure.then(|| {
            div()
                .id("contracts-columns-unsure")
                .test_support()
                .text_color(theme.warning)
                .child("The contract prints this only once. Check which columns it is for.")
        });
        let entries = self.entries.read(cx).list(cx);
        let mut same = list.of_value(&own.key);
        let is_entered = same.any(|(_, one)| entries.of_origin(&one.key).is_some());
        let entered = is_entered.then(|| {
            div().text_color(theme.warning).child(
                "It is already on the list \"New rows\". If you change the columns, remove it \
                 there and enter it again.",
            )
        });
        Some(
            v_flex()
                .gap_1()
                .child(div().text_color(theme.muted_foreground).child("Applies to"))
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .children(buttons)
                        .children(again),
                )
                .children(unsure)
                .children(entered),
        )
    }

    /// Remembers the columns of a value; none lets the app decide.
    fn save_columns(
        &mut self,
        value: &str,
        labels: &BTreeSet<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.list(cx).file_name().map(str::to_owned) else {
            return;
        };
        let mut store = self.store.borrow_mut();
        let saved = store.save_contract_columns(&file, value, labels);
        drop(store);
        self.changed(saved, cx);
        // Its conditions can be others now.
        let first = self.list(cx).of_value(value).next();
        if let Some(index) = first.map(|(index, _)| index) {
            self.select(ContractItem::Condition(index), window, cx);
        }
    }
}
