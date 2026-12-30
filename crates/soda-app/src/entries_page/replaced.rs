//! The rows that a new contract replaces or does not have.

use std::collections::BTreeMap;

use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, SharedString, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable, Sizable, button::Button, checkbox::Checkbox, h_flex,
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{EntryField, EntryRow};

use super::{EntriesView, sign::row_name};
use crate::{
    entries::{EntryItem, RowEnd},
    text,
};

/// What the user chose apart from what the app suggests, by number.
#[derive(Debug, Default)]
pub(super) struct Choices {
    replaced: BTreeMap<String, bool>,
    ends: BTreeMap<String, RowEnd>,
}

/// What helps to tell rows of several contracts apart.
fn row_line(row: &EntryRow, grants: Option<String>) -> String {
    let ticket = row.get(EntryField::Ticket);
    let ticket = if ticket.is_empty() {
        "no ticket"
    } else {
        ticket
    };
    let grants = grants.unwrap_or_else(|| "unclear discount".to_owned());
    let words = [
        &grants,
        row.get(EntryField::Invoicing),
        row.get(EntryField::Validity),
        ticket,
    ];
    let words = words.into_iter().filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" · ")
}

impl EntriesView {
    fn part(cx: &Context<Self>) -> Div {
        v_flex()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(cx.theme().border)
    }

    fn named(&self, row: &EntryRow, cx: &Context<Self>) -> Div {
        let book = self.list(cx).book().ok();
        let grants = book.and_then(|book| book.grants(row.id()));
        let line = row_line(row, grants.map(|own| own.to_string()));
        v_flex().flex_1().min_w_0().child(row_name(row)).child(
            div()
                .text_color(cx.theme().muted_foreground)
                .child(format!("Row {} · {line}", row.row)),
        )
    }

    /// The signed rows that still count next to a supplier's drafts.
    pub(super) fn replaced_part(
        &self,
        supplier: &str,
        ticket: &str,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let rows = self.list(cx).replaceable(supplier);
        if rows.is_empty() {
            return None;
        }
        let mut chosen = Vec::new();
        let lines: Vec<Div> = rows
            .into_iter()
            .enumerate()
            .map(|(place, (row, is_likely))| {
                let id = row.id().to_owned();
                let is_ticked = self.choices.replaced.get(&id).copied();
                let is_ticked = is_ticked.unwrap_or(is_likely);
                if is_ticked {
                    chosen.push(id.clone());
                }
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        Checkbox::new(("replaced-row", place))
                            .checked(is_ticked)
                            .on_change(cx.listener(move |this, ticked: &bool, _, cx| {
                                this.choices.replaced.insert(id.clone(), *ticked);
                                cx.notify();
                            })),
                    )
                    .child(self.named(row, cx))
            })
            .collect();
        let label = format!("Make {} improbable", text::count(chosen.len(), "row"));
        let ticket = ticket.to_owned();
        let save = Button::new("replaced-save")
            .label(label)
            .disabled(chosen.is_empty())
            .on_click(cx.listener(move |this, _, _, cx| {
                let saved = {
                    let store = this.store.clone();
                    let mut store = store.borrow_mut();
                    this.list(cx).save_replaced(&chosen, &ticket, &mut store)
                };
                this.saved(saved, cx);
            }));
        Some(
            Self::part(cx)
                .child(div().text_color(cx.theme().warning).child(
                    "These signed rows still count next to the draft. Tick those that the new \
                     contract replaces. They count again if the draft is cancelled.",
                ))
                .children(lines)
                .child(h_flex().child(save)),
        )
    }

    /// The rows that the signed contract of a supplier does not have.
    pub(super) fn dropped_part(&self, supplier: &str, cx: &Context<Self>) -> Option<Div> {
        let list = self.list(cx);
        let contract = self.contract.as_ref();
        let contract = contract.filter(|own| own.supplier == supplier);
        if contract.is_some_and(|own| own.contract.supplement.is_some()) {
            return None;
        }
        let mentioned = contract.map(|own| &own.mentioned);
        let rows = list.dropped(supplier, mentioned);
        if rows.is_empty() {
            return None;
        }
        let mut ends = Vec::with_capacity(rows.len());
        let lines: Vec<Div> = rows
            .into_iter()
            .enumerate()
            .map(|(place, (row, likely))| {
                let end = self.choices.ends.get(row.id()).copied().unwrap_or(likely);
                if end != RowEnd::Stays {
                    ends.push((row.id().to_owned(), end));
                }
                self.dropped_row(place, row, end, cx)
            })
            .collect();
        let has_postings = list.no_numbers().is_none();
        let label = format!("Put {} on the list", text::count(ends.len(), "row"));
        let save = Button::new("dropped-save")
            .label(label)
            .disabled(ends.is_empty())
            .on_click(cx.listener(move |this, _, _, cx| {
                let saved = {
                    let store = this.store.clone();
                    let mut store = store.borrow_mut();
                    let day = this.today.day;
                    this.list(cx).save_ends(&ends, day, &mut store)
                };
                this.saved(saved, cx);
            }));
        let theme = cx.theme();
        Some(
            Self::part(cx)
                .child(div().child(
                    "The new contract does not have these rows. Those with invoices of this year \
                     are cancelled, the others are deleted.",
                ))
                .when(!has_postings, |part| {
                    part.child(
                        div()
                            .id("dropped-no-postings")
                            .test_support()
                            .text_color(theme.warning)
                            .child(
                                "Load the SAP postings on the first page: without them the app \
                                 does not know which rows were invoiced.",
                            ),
                    )
                })
                .children(lines)
                .child(h_flex().child(save)),
        )
    }

    fn dropped_row(&self, place: usize, row: &EntryRow, end: RowEnd, cx: &Context<Self>) -> Div {
        let list = self.list(cx);
        let invoiced = list.was_invoiced(row.id());
        let choice = |id: &'static str, label: &'static str, own: RowEnd| {
            let number = row.id().to_owned();
            Button::new((id, place))
                .small()
                .label(label)
                .selected(end == own)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.choices.ends.insert(number.clone(), own);
                    cx.notify();
                }))
        };
        let state = match invoiced {
            Some(true) => "Invoiced this year",
            Some(false) => "Not invoiced this year",
            None => "Invoices unknown",
        };
        let hints = list.book().ok().filter(|_| end == RowEnd::Deleted);
        let hints = hints.map_or_else(Vec::new, |book| book.deletion_hints(row.id()));
        let theme = cx.theme();
        v_flex()
            .gap_1()
            .child(self.named(row, cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(choice("dropped-stays", "Stays", RowEnd::Stays))
                    .child(choice("dropped-cancel", "Cancel, Old", RowEnd::Cancelled))
                    // An invoiced row is still needed.
                    .child(
                        choice("dropped-delete", "Delete", RowEnd::Deleted)
                            .disabled(invoiced == Some(true)),
                    )
                    .child(div().text_color(theme.muted_foreground).child(state)),
            )
            .children(
                hints
                    .into_iter()
                    .map(|one| div().text_color(theme.warning).child(one.to_string())),
            )
    }

    /// The rows that somebody else made improbable, after a draft was
    /// cancelled.
    pub(super) fn improbable_part(&self, supplier: &str, cx: &Context<Self>) -> Option<Div> {
        let rows = self.list(cx).left_improbable(supplier);
        if rows.is_empty() {
            return None;
        }
        let lines: Vec<Div> = rows
            .into_iter()
            .enumerate()
            .map(|(place, row)| {
                let id = row.id().to_owned();
                h_flex().gap_2().child(self.named(row, cx)).child(
                    Button::new(("improbable-counts", place))
                        .small()
                        .label("Count again")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let book = this.list(cx).book();
                            let changes = book.map(|book| book.count_again(&id));
                            this.add_changes(&changes.unwrap_or_default(), cx);
                        })),
                )
            })
            .collect();
        Some(
            Self::part(cx)
                .child(div().text_color(cx.theme().muted_foreground).child(
                    "These rows are improbable, but not because of this app. They stay so unless \
                     you let them count again:",
                ))
                .children(lines),
        )
    }

    /// A row to delete.
    pub(super) fn deleted_panel(&self, index: usize, cx: &Context<Self>) -> Option<Div> {
        let list = self.list(cx);
        let id = list.dropped_ids().nth(index)?;
        let hints = list.book().ok().map(|book| book.deletion_hints(id));
        let theme = cx.theme();
        let warning = theme.warning;
        Some(
            v_flex()
                .p_4()
                .gap_3()
                .child(div().text_base().child(SharedString::from(id.to_owned())))
                .child("Its row is deleted, because the new contract does not have it.")
                .children(
                    hints
                        .into_iter()
                        .flatten()
                        .map(|one| div().text_color(warning).child(one.to_string())),
                )
                .child(div().text_color(theme.muted_foreground).child(
                    "The file lists it under \"Changes\". It leaves this list once a workbook \
                     without the row is opened here.",
                ))
                .child(h_flex().child(Self::remove_button(EntryItem::Dropped(index), cx))),
        )
    }
}
