//! Takes over what another year had.

use std::collections::HashSet;

use gpui_kit::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex, v_flex,
    },
    div, px,
};
use soda_store::AgreementId;

use super::CalculatePage;
use crate::{
    calculation::{
        CalculationList,
        agreed::{Kind, Offer},
    },
    text,
};

/// What another year had, and what is ticked.
pub(super) struct Offered {
    offers: Vec<Offer>,
    ticked: HashSet<AgreementId>,
}

impl Offered {
    /// Everything is ticked that the workbook can have.
    pub(super) fn new(list: &CalculationList) -> Self {
        let offers = list.offers();
        let complete = offers.iter().filter(|offer| offer.missing.is_empty());
        Self {
            ticked: complete.map(|offer| offer.id).collect(),
            offers,
        }
    }
}

fn title(offer: &Offer) -> String {
    let kind = match offer.kind {
        Kind::Levels => "Shared levels",
        Kind::Maximum => "Maximum",
        Kind::Rate => "Rate",
    };
    let form = &offer.form;
    let parts = [
        kind,
        &offer.supplier,
        &form.conditions,
        &format!("{} {}", form.currency, form.amounts),
    ];
    let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join(" · ")
}

impl CalculatePage {
    fn tick_offer(&mut self, id: AgreementId, ticked: bool, cx: &mut Context<Self>) {
        let all = &mut self.agreed.offered.ticked;
        if ticked {
            all.insert(id);
        } else {
            all.remove(&id);
        }
        cx.notify();
    }

    /// Decides about what is ticked.
    fn decide_offers(&mut self, apply: bool, cx: &mut Context<Self>) {
        let year = self.list(cx).quarter().year();
        let offered = &self.agreed.offered;
        let offers = offered.offers.iter().map(|offer| offer.id);
        let ids: Vec<_> = offers.filter(|id| offered.ticked.contains(id)).collect();
        let decided = self.store.borrow_mut().decide_agreements(year, &ids, apply);
        self.agreed_changed(decided, cx);
    }

    /// Says on every list that something is not decided.
    pub(in crate::calculate_page) fn offers_note(
        &self,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let count = self.agreed.offered.offers.len();
        if count == 0 || self.shows_agreed {
            return None;
        }
        let list = self.list(cx);
        let (from, year) = (list.offered_year(), list.quarter().year());
        let text = format!(
            "⚠ {} of {from} not decided for {year}, so the results can differ.",
            text::count(count, "shared level or maximum")
        );
        Some(
            h_flex()
                .id("calculate-offers")
                .test_support()
                .gap_3()
                .text_color(cx.theme().warning)
                .child(text)
                .child(
                    Button::new("calculate-show-offers")
                        .label("Decide…")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shows_agreed = true;
                            cx.notify();
                        })),
                ),
        )
    }

    /// The list with the ticks.
    pub(super) fn offers_view(&self, cx: &Context<Self>) -> Option<Div> {
        let offered = &self.agreed.offered;
        if offered.offers.is_empty() {
            return None;
        }
        let list = self.list(cx);
        let (from, year) = (list.offered_year(), list.quarter().year());
        let lines: Vec<_> = offered
            .offers
            .iter()
            .enumerate()
            .map(|(index, offer)| self.offer_line(index, offer, cx))
            .collect();
        let count = offered.ticked.len();
        let button = |id: &'static str, label: String, apply| {
            Button::new(id)
                .label(label)
                .disabled(count == 0)
                .on_click(cx.listener(move |this, _, _, cx| this.decide_offers(apply, cx)))
        };
        Some(
            v_flex()
                .gap_2()
                .p_3()
                .border_1()
                .border_color(cx.theme().warning)
                .rounded(cx.theme().radius)
                .child(format!(
                    "Recorded for {from}: what still applies in {year}?"
                ))
                .child(
                    v_flex()
                        .id("agreed-offers")
                        .test_support()
                        .gap_1()
                        .max_h(px(220.))
                        .overflow_y_scroll()
                        .children(lines),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            button("agreed-take", format!("Take over ({count})"), true).primary(),
                        )
                        .child(button(
                            "agreed-refuse",
                            format!("Not for {year} ({count})"),
                            false,
                        )),
                ),
        )
    }

    fn offer_line(&self, index: usize, offer: &Offer, cx: &Context<Self>) -> Div {
        let id = offer.id;
        let missing = (!offer.missing.is_empty()).then(|| warning(&offer.missing, cx));
        v_flex()
            .child(
                Checkbox::new(("agreed-offer", index))
                    .label(title(offer))
                    .checked(self.agreed.offered.ticked.contains(&id))
                    .on_change(cx.listener(move |this, ticked: &bool, _, cx| {
                        this.tick_offer(id, *ticked, cx);
                    })),
            )
            .children(missing)
    }
}

fn warning(missing: &[String], cx: &App) -> Div {
    div().pl_6().text_color(cx.theme().warning).child(format!(
        "⚠ Not among the conditions that count in this workbook: {}",
        missing.join(", ")
    ))
}
