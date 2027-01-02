//! What accounting has booked, split conditions, and postings that belong to
//! nothing.

use gpui_kit::{
    App, AppContext, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputState},
        v_flex,
    },
    div,
};
use soda_core::{Quarter, SapInvoiced, SplitLink};

use super::{AccrualsPage, Message};
use crate::{panel::line, text};

/// Where the user links a split condition.
pub(super) struct LinkForm {
    quarter: Quarter,
    from: Entity<InputState>,
    to: Entity<InputState>,
    note: Entity<InputState>,
}

impl LinkForm {
    pub(super) fn new(
        quarter: Quarter,
        window: &mut Window,
        cx: &mut Context<AccrualsPage>,
    ) -> Self {
        let mut input =
            |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        Self {
            quarter,
            from: input("Number on the invoice"),
            to: input("Counts for condition"),
            note: input("Why? For example: split into two rows"),
        }
    }

    pub(super) fn note(&self) -> &Entity<InputState> {
        &self.note
    }

    fn link(&self, cx: &App) -> SplitLink {
        let typed = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        SplitLink {
            from: typed(&self.from),
            quarter: self.quarter,
            to: typed(&self.to),
            note: typed(&self.note),
        }
    }
}

fn heading(text: String, cx: &App) -> Div {
    div().text_color(cx.theme().muted_foreground).child(text)
}

/// A framed line with room for a button.
fn card(text: String, note: String, cx: &App) -> Div {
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
                .child(text)
                .child(div().text_color(cx.theme().muted_foreground).child(note)),
        )
}

impl AccrualsPage {
    fn fill_link(&mut self, link: &SplitLink, window: &mut Window, cx: &mut Context<Self>) {
        self.link.quarter = link.quarter;
        for (input, text) in [(&self.link.from, &link.from), (&self.link.to, &link.to)] {
            input.update(cx, |input, cx| input.set_value(text.clone(), window, cx));
        }
        cx.notify();
    }

    /// Types the condition that the invoices count for.
    #[cfg(test)]
    pub(crate) fn set_link_target(
        &mut self,
        to: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.link
            .to
            .update(cx, |input, cx| input.set_value(to.to_owned(), window, cx));
    }

    fn save_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link.link(cx);
        if let Some(problem) = self.list(cx).problem(&link) {
            self.message = Some(Message::Error(problem.into()));
            return cx.notify();
        }
        let saved = self.store.borrow().save_split_link(&link);
        if saved.is_ok() {
            for input in [&self.link.from, &self.link.to, &self.link.note] {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
        self.message = None;
        self.saved(saved, cx);
    }

    fn remove_link(&mut self, link: &SplitLink, cx: &mut Context<Self>) {
        let store = self.store.borrow();
        let removed = store.remove_split_link(&link.from, link.quarter);
        drop(store);
        self.saved(removed, cx);
    }

    pub(super) fn sap_view(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        v_flex()
            .id("accruals-sap")
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_6()
            .child(self.booked(cx))
            .child(self.links(cx))
            .child(self.loose(cx))
    }

    /// What accounting has booked next to what the app says.
    fn booked(&self, cx: &Context<Self>) -> Div {
        let list = self.list(cx);
        let quarter = list.month().quarter();
        let totals = list.totals();
        let own = [
            ("To be invoiced", totals.to_invoice),
            ("Accrual", totals.accrual),
            ("Together", totals.total()),
        ]
        .map(|(name, part)| {
            let (ifrs, hgb) = (text::amount(part.ifrs), text::amount(part.hgb));
            line(name, format!("IFRS {ifrs} · HGB {hgb} EUR"))
        });
        let booked = list
            .invoices()
            .postings()
            .map_or_else(Vec::new, |postings| postings.accrued(quarter));
        let none = if list.invoices().file.is_none() {
            "Choose the file with the SAP postings on the first screen to see it here."
        } else {
            "Nothing is booked for this quarter."
        };
        let none = booked.is_empty().then(|| div().child(none));
        let booked = booked.into_iter().map(|(month, euros)| {
            let name = format!(
                "End of {} {}",
                text::months(&[month.number()]),
                month.year()
            );
            line(name, format!("{} EUR", text::amount(euros)))
        });
        let quarter = text::quarter(quarter);
        let column = || v_flex().w_1_2().gap_1();
        h_flex()
            .items_start()
            .gap_8()
            .child(
                column()
                    .child(heading(
                        format!("Booked as accruals for {quarter}, less what was released"),
                        cx,
                    ))
                    .children(none)
                    .children(booked),
            )
            .child(
                column()
                    .child(heading("In this closing".to_owned(), cx))
                    .children(own),
            )
    }

    fn links(&self, cx: &mut Context<Self>) -> Div {
        let list = self.list(cx);
        let suggestions: Vec<_> = list
            .suggestions()
            .into_iter()
            .enumerate()
            .map(|(index, link)| {
                let text = format!(
                    "The invoice of {} for {} has the amount that {} lacks",
                    link.from,
                    text::quarter(link.quarter),
                    link.to
                );
                card(
                    text,
                    "Same supplier; nothing else is due for it".to_owned(),
                    cx,
                )
                .child(
                    Button::new(("accruals-fill-link", index))
                        .label("Fill in")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.fill_link(&link, window, cx);
                        })),
                )
            })
            .collect();
        let known: Vec<_> = list
            .invoices()
            .links
            .iter()
            .enumerate()
            .map(|(index, link)| {
                let quarter = text::quarter(link.quarter);
                let text = format!("{} for {quarter} counts for {}", link.from, link.to);
                let link = link.clone();
                card(text, link.note.clone(), cx).child(
                    Button::new(("accruals-remove-link", index))
                        .label("Remove")
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_link(&link, cx))),
                )
            })
            .collect();
        let quarters: Vec<_> = list
            .quarters()
            .into_iter()
            .map(|quarter| {
                Button::new(("accruals-link-quarter", usize::from(quarter.number())))
                    .label(SharedString::from(text::quarter(quarter)))
                    .selected(quarter == self.link.quarter)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.link.quarter = quarter;
                        cx.notify();
                    }))
            })
            .collect();
        let field = |id: &'static str, input: &Entity<InputState>| {
            div().id(id).test_support().child(Input::new(input))
        };
        let incomplete = self.link.note.read(cx).value().trim().is_empty();
        v_flex()
            .gap_2()
            .child(heading(
                "Split conditions: invoices with an old number count for another condition"
                    .to_owned(),
                cx,
            ))
            .children(suggestions)
            .child(
                h_flex()
                    .gap_2()
                    .child(field("accruals-link-from", &self.link.from).w_56())
                    .child(h_flex().gap_1().children(quarters))
                    .child(field("accruals-link-to", &self.link.to).w_56())
                    .child(field("accruals-link-note", &self.link.note).flex_1())
                    .child(
                        Button::new("accruals-link")
                            .primary()
                            .label("Link")
                            .disabled(incomplete)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_link(window, cx);
                            })),
                    ),
            )
            .children(known)
    }

    /// Postings that count nowhere.
    fn loose(&self, cx: &Context<Self>) -> Div {
        let list = self.list(cx);
        let invoices = list.invoices();
        let Some(postings) = invoices.postings() else {
            return div();
        };
        let invoice = |one: SapInvoiced| {
            let quarter = text::quarter(one.quarter);
            line(
                format!("{} for {quarter}", one.condition),
                format!("{} {}", text::amount(one.amount), one.currency),
            )
        };
        let foreign: Vec<_> = list.foreign().into_iter().map(invoice).collect();
        let strangers = list.strangers();
        let total = (!strangers.is_empty()).then(|| {
            let name = "Invoices of conditions that the workbook does not count, together";
            line(
                name,
                format!("{} EUR", text::amount(list.strangers_total())),
            )
        });
        let strangers = total.into_iter().chain(strangers.into_iter().map(invoice));
        let loose = postings.loose.iter().map(|one| {
            let name = if one.text.is_empty() {
                "No text"
            } else {
                &one.text
            };
            let count = text::count(usize::try_from(one.count).unwrap_or_default(), "posting");
            line(
                format!("{name} · {}", one.account),
                format!("{} EUR · {count}", text::amount(one.euros)),
            )
        });
        let lines: Vec<_> = strangers.chain(loose).collect();
        let title = if lines.is_empty() {
            "Every posting belongs to a condition or an accrual."
        } else {
            "Postings that count nowhere: the workbook does not count such a condition, or the \
             text names none"
        };
        let foreign =
            (!foreign.is_empty()).then(|| {
                v_flex()
                    .id("accruals-foreign")
                    .test_support()
                    .gap_1()
                    .child(div().text_color(cx.theme().warning).child(
                        "⚠ Posted in another currency than the condition's: is that intended?",
                    ))
                    .children(foreign)
            });
        v_flex().gap_6().children(foreign).child(
            v_flex()
                .gap_1()
                .child(heading(title.to_owned(), cx))
                .children(lines),
        )
    }
}
