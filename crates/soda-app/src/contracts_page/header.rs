//! The lists, the files and what the contract says about itself.

use gpui_kit::{
    Context, Div, ParentElement, Styled,
    component::{
        ActiveTheme, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
    },
    div,
    prelude::FluentBuilder,
};

use super::ContractsPage;
use crate::{contracts::ContractTab, review::Closed, text};

impl ContractsPage {
    pub(super) fn header(&self, cx: &mut Context<Self>) -> Div {
        let items = self.table.read(cx).delegate();
        let shown = items.tab();
        let tabs: Vec<_> = ContractTab::ALL
            .into_iter()
            .enumerate()
            .map(|(index, tab)| {
                let name = match tab {
                    ContractTab::Open => "To check",
                    ContractTab::Accepted => "Accepted",
                    ContractTab::Same => "Same as Excel",
                    ContractTab::Unmentioned => "Only in Excel",
                    ContractTab::ToRead => "To read",
                };
                let count = items.list.items(tab).len();
                Button::new(("contracts-tab", index))
                    .ghost()
                    .label(format!("{name}  {count}"))
                    .selected(tab == shown && !self.shows_entries)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_tab(tab, cx)))
            })
            .collect();
        let count = self.entries.read(cx).list(cx).items().len();
        let entries = Button::new("contracts-new-rows")
            .ghost()
            .label(format!("New rows  {count}"))
            .selected(self.shows_entries)
            .on_click(cx.listener(|this, _, _, cx| this.show_entries(cx)));
        // A contract that cannot be read has no lists to go back to.
        let is_unread = items.list.contract().is_none() && !items.list.files().is_empty();
        let back = (self.shows_entries && is_unread).then(|| {
            Button::new("contracts-files")
                .ghost()
                .label("Contracts")
                .on_click(cx.listener(|this, _, _, cx| this.show_tab(ContractTab::Open, cx)))
        });
        let again = (self.shows_entries && items.list.contract().is_some()).then(|| {
            Button::new("contracts-return")
                .label("← Back to the contract")
                .on_click(cx.listener(|this, _, window, cx| this.show_contract(window, cx)))
        });
        h_flex()
            .gap_4()
            .child(
                Button::new("contracts-back")
                    .ghost()
                    .label("← Files")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
            )
            .children(self.year_switch(cx))
            .child(
                h_flex()
                    .gap_1()
                    .when(items.list.contract().is_some(), |header| {
                        header.children(tabs)
                    })
                    .children(back)
                    .child(entries),
            )
            .children(again)
    }

    /// The contracts to choose from.
    pub(super) fn files(&self, cx: &mut Context<Self>) -> Div {
        let list = self.list(cx);
        let current = list.current();
        let files: Vec<_> = list
            .files()
            .iter()
            .enumerate()
            .map(|(index, file)| {
                let label = match &file.contract {
                    Ok(_) => file.name.clone(),
                    Err(_) => format!("{} (cannot be read)", file.name),
                };
                Button::new(("contracts-file", index))
                    .small()
                    .label(label)
                    .selected(index == current)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.show_file(index, window, cx)),
                    )
            })
            .collect();
        h_flex().flex_wrap().gap_2().children(files)
    }

    /// Whether the contract is signed; drafts are entered as such.
    pub(super) fn signed_line(&self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let is_unsigned = self.list(cx).is_unsigned();
        let choice = |id: &'static str, label: &'static str, is_signed: bool| {
            Button::new(id)
                .small()
                .label(label)
                .selected(is_unsigned != is_signed)
                .on_click(cx.listener(move |this, _, _, cx| this.set_signed(is_signed, cx)))
        };
        let signed = choice("contracts-signed", "Signed", true);
        let unsigned = choice("contracts-unsigned", "Not signed yet", false);
        let line = h_flex()
            .gap_3()
            .child(h_flex().gap_1().child(signed).child(unsigned));
        if !is_unsigned {
            return line;
        }
        let missing = self.not_drafted(cx).len();
        let enter = (missing > 0).then(|| {
            Button::new("contracts-enter-drafts")
                .small()
                .primary()
                .label(format!(
                    "Enter {} as drafts",
                    text::count(missing, "condition")
                ))
                .on_click(cx.listener(|this, _, window, cx| this.enter_drafts(window, cx)))
        });
        line.children(enter).child(div().text_color(muted).child(
            "New rows become drafts. With each of them you choose which signed rows do not count \
             until it is signed.",
        ))
    }
}
