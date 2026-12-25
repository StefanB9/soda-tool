//! The panel about the selected amount.

use gpui_kit::{
    App, Context, Div, InteractiveElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{ActiveTheme, button::Button, h_flex, v_flex},
    div,
    prelude::FluentBuilder,
};
use soda_core::{Billing, OutputCondition, OutputItem, Progress};

use super::OutputsPage;
use crate::{outputs::words, text};

impl OutputsPage {
    pub(super) fn panel(&self, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let Some((index, (item, condition))) = self
            .selected
            .and_then(|index| Some((index, self.list(cx).line(index)?)))
        else {
            return v_flex()
                .p_4()
                .text_color(muted)
                .child("Select an amount to see what the file will say.");
        };
        let supplier = |id, label, ticked| {
            Button::new(id)
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| this.tick_supplier(index, ticked, cx)))
        };
        v_flex()
            .p_4()
            .gap_3()
            .child(
                div()
                    .text_base()
                    .child(format!("{} · {}", condition.id, condition.supplier)),
            )
            .child(div().text_color(muted).child(condition.description.clone()))
            .children(
                words::notes(item, condition)
                    .into_iter()
                    .map(|note| div().text_color(cx.theme().warning).child(note)),
            )
            .when(self.list(cx).needs_reason(index), |panel| {
                panel.child(self.reason_section(index, cx))
            })
            .child(figures(item, condition, cx))
            .when_some(open(item), |panel, billing| {
                panel.when(!billing.split.shares.is_empty(), |panel| {
                    panel.child(split(billing, cx))
                })
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(supplier("outputs-supplier-off", "Supplier waits", false))
                    .child(supplier("outputs-supplier-on", "Tick supplier", true)),
            )
    }
}

fn open(item: &OutputItem) -> Option<&Billing> {
    match &item.state {
        Progress::Open(billing) => Some(billing),
        Progress::Held(_) | Progress::Done => None,
    }
}

fn line(name: impl Into<String>, value: String) -> Div {
    h_flex()
        .gap_3()
        .items_start()
        .child(div().w_40().flex_none().child(name.into()))
        .child(div().flex_1().min_w_0().text_right().child(value))
}

fn figures(item: &OutputItem, condition: &OutputCondition, cx: &App) -> Div {
    let mut lines = vec![
        ("File", words::kind(condition.kind).to_owned()),
        ("Quarter", text::quarter(item.quarter)),
        (
            "Due",
            format!("{} {}", text::amount_or_dash(item.due), condition.currency),
        ),
        ("Invoiced before", text::amount_or_dash(item.invoiced)),
    ];
    if let Some(billing) = open(item) {
        lines.push((
            if billing.replaces {
                "Cancel and bill again"
            } else {
                "To bill"
            },
            text::amount(billing.amount),
        ));
        lines.push(("Period", words::days(billing.period)));
    }
    if let Some(percent) = condition.percent {
        lines.push(("Percentage reached", text::share(percent)));
    }
    if let Some(fixed) = condition.fixed {
        lines.push(("Fixed amount reached", text::amount(fixed)));
    }
    for (name, value) in [
        ("SAP number", &condition.sap_number),
        ("Name in SAP", &condition.sap_name),
        ("Contractor", &condition.contractor),
    ] {
        lines.push((name, value.clone()));
    }
    if condition.recipient != condition.sap_number && !condition.recipient.is_empty() {
        lines.push(("Invoice goes to", condition.recipient.clone()));
    }
    v_flex()
        .gap_1()
        .text_color(cx.theme().foreground)
        .children(lines.into_iter().map(|(name, value)| line(name, value)))
}

fn split(billing: &Billing, cx: &App) -> impl gpui_kit::IntoElement {
    let lines = billing.split.shares.iter().map(|share| {
        line(
            share.account.clone(),
            format!(
                "{}   {}",
                text::share(share.share),
                text::amount(billing.amount * share.share)
            ),
        )
    });
    v_flex()
        .id("outputs-split")
        .test_support()
        .gap_1()
        .child(
            div()
                .text_color(cx.theme().muted_foreground)
                .child("Accounts"),
        )
        .children(lines)
}
