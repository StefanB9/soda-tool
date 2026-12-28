//! The lists, the files and what the contract says about itself.

use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        select::Select,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::Contract;

use super::ContractsPage;
use crate::{
    contracts::{ContractTab, Supplier},
    review::Closed,
    text,
};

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
        h_flex()
            .gap_4()
            .child(
                Button::new("contracts-back")
                    .ghost()
                    .label("← Files")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
            )
            .child(
                h_flex()
                    .gap_1()
                    .when(items.list.contract().is_some(), |header| {
                        header.children(tabs)
                    })
                    .children(back)
                    .child(entries),
            )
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
            "New rows become drafts, and the signed rows stay as they are until it is signed.",
        ))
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
        let color = if contract.until.is_some() {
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
            .child(div().flex_1().truncate().text_color(color).child(term))
    }
}

/// How long a contract is valid.
fn term(contract: &Contract) -> String {
    let (Some(from), Some(until)) = (contract.from, contract.until) else {
        return "Its term cannot be read. Check it yourself.".to_owned();
    };
    let extended = if contract.extended {
        "extended every year"
    } else {
        "not extended"
    };
    format!("{} to {}, {extended}", text::day(from), text::day(until))
}
