//! The panel about the selected line, and the decision about a proposal.

use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        input::Input,
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{ClosingLine, Counts};

use super::{AccrualsPage, table};
use crate::{outputs::words, panel::line, text};

impl AccrualsPage {
    pub(super) fn panel(&self, cx: &Context<Self>) -> Div {
        let selected = self.selected.and_then(|index| self.list(cx).line(index));
        let Some(one) = selected else {
            return v_flex()
                .p_4()
                .text_color(cx.theme().muted_foreground)
                .child("Select a line to see how it is calculated.");
        };
        let title = if one.condition.is_empty() {
            one.supplier.clone()
        } else {
            format!("{} · {}", one.condition, one.supplier)
        };
        v_flex()
            .p_4()
            .gap_3()
            .child(div().text_base().child(title))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(one.description.clone()),
            )
            .children(
                warnings(one).map(|warning| div().text_color(cx.theme().warning).child(warning)),
            )
            .child(figures(one))
            .when(Self::is_proposal(one.source), |panel| {
                panel.child(self.decision(cx))
            })
    }

    /// A supplier whose purchases were never reported.
    pub(super) fn missing_panel(&self, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let missing = self.list(cx).missing("");
        let one = self.selected.and_then(|index| missing.get(index));
        let Some((_, one)) = one else {
            return v_flex()
                .p_4()
                .text_color(muted)
                .child("Select a supplier to say that nothing was bought.");
        };
        let ticked = self.counts.ifrs;
        let empty = self.note.read(cx).value().trim().is_empty();
        v_flex()
            .p_4()
            .gap_3()
            .child(div().text_base().child(one.supplier.clone()))
            .child(line("Missing since", text::quarter(one.since)))
            .child(line("Conditions", one.conditions.to_string()))
            .child(line("Depends on it, IFRS", text::amount(one.amount)))
            .child(
                Checkbox::new("accruals-no-purchases")
                    .label("No purchases: nothing is estimated")
                    .checked(ticked)
                    .on_change(cx.listener(|this, ticked: &bool, _, cx| {
                        this.counts.ifrs = *ticked;
                        cx.notify();
                    })),
            )
            .child(self.note_and_save(ticked && empty, cx))
    }

    fn decision(&self, cx: &Context<Self>) -> Div {
        let counts = self.counts;
        let missing = counts != Counts::default() && self.note.read(cx).value().trim().is_empty();
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        Checkbox::new("accruals-ifrs")
                            .label("Counts for IFRS")
                            .checked(counts.ifrs)
                            .on_change(cx.listener(|this, ticked: &bool, _, cx| {
                                this.counts.ifrs = *ticked;
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("accruals-hgb")
                            .label("Counts for HGB")
                            .checked(counts.hgb)
                            .on_change(cx.listener(|this, ticked: &bool, _, cx| {
                                this.counts.hgb = *ticked;
                                cx.notify();
                            })),
                    ),
            )
            .child(self.note_and_save(missing, cx))
    }

    /// Where the user types why, and saves it.
    fn note_and_save(&self, missing: bool, cx: &Context<Self>) -> Div {
        h_flex()
            .gap_2()
            .child(
                div()
                    .id("accruals-why")
                    .test_support()
                    .flex_1()
                    .child(Input::new(&self.note)),
            )
            .child(
                Button::new("accruals-decide")
                    .primary()
                    .label("Save")
                    .disabled(missing)
                    .on_click(cx.listener(|this, _, _, cx| this.decide(cx))),
            )
    }
}

fn warnings(line: &ClosingLine) -> impl Iterator<Item = String> {
    let open = line.open();
    let below = open.ifrs.is_some_and(|open| open.is_sign_negative());
    [
        line.is_unknown()
            .then_some("This cannot be calculated, so it is not in the closing."),
        (below && !line.condition.is_empty()).then_some("More was invoiced than is earned so far."),
    ]
    .into_iter()
    .flatten()
    .map(str::to_owned)
    .chain(line.missing.map(|missing| {
        let since = text::quarter(missing.since);
        if missing.estimated {
            let amount = text::amount(missing.amount);
            format!(
                "Purchases are missing since {since}. {amount} of the IFRS amount is estimated."
            )
        } else {
            format!("No purchases since {since}.")
        }
    }))
}

fn figures(one: &ClosingLine) -> Div {
    let (open, parts) = (one.open(), one.parts());
    let mut lines = vec![
        ("Company", one.company.clone()),
        ("Type", one.kind.map_or("Not known", words::kind).to_owned()),
        ("Earned, IFRS", text::amount_or_dash(one.earned.ifrs)),
        ("Earned, HGB", text::amount_or_dash(one.earned.hgb)),
        ("Due so far", text::amount_or_dash(one.due)),
        ("Invoiced", text::amount(one.invoiced)),
        ("Open, IFRS", text::amount_or_dash(open.ifrs)),
        ("Open, HGB", text::amount_or_dash(open.hgb)),
        ("To be invoiced, IFRS", text::amount(parts.to_invoice.ifrs)),
        ("To be invoiced, HGB", text::amount(parts.to_invoice.hgb)),
        ("Accrual, IFRS", text::amount(parts.accrual.ifrs)),
        ("Accrual, HGB", text::amount(parts.accrual.hgb)),
        ("Counts for", table::counts(one.counts).to_owned()),
    ];
    if !one.note.is_empty() {
        lines.push(("Note", one.note.clone()));
    }
    v_flex()
        .gap_1()
        .children(lines.into_iter().map(|(name, value)| line(name, value)))
}
