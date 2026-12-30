//! The questions about a draft and what was decided.

use gpui_kit::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::Input,
        select::Select,
        v_flex,
    },
    div,
};
use soda_core::{
    CellChange, Contract, ContractTerm, EntryBook, EntryCell, EntryField, EntryRow, SignedDraft,
    Signing,
};

use super::{EntriesView, SignForm, Target, free, row_name};
use crate::{entries::EntryList, text, ticket_link::new_value};

/// A cell's text; an empty one is named.
fn shown(cell: &EntryCell) -> String {
    match cell {
        EntryCell::Empty => "empty".to_owned(),
        cell => cell.to_string(),
    }
}

fn change_lines(id: &'static str, changes: &[CellChange], book: &EntryBook) -> Vec<Div> {
    changes
        .iter()
        .enumerate()
        .map(|(index, change)| {
            let new = book.linked(change.column, change.new.clone());
            let old = format!("{} →", shown(&change.old));
            h_flex()
                .gap_2()
                .items_start()
                .child(div().w_40().flex_none().child(change.header.clone()))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .flex_wrap()
                        .gap_1()
                        .child(old)
                        .child(new_value((id, index), new)),
                )
        })
        .collect()
}

/// Where the row is whose number a draft gets.
fn old_row(signed: &SignedDraft, draft: &EntryRow, book: &EntryBook) -> Option<u32> {
    let Signing::Keeps(id) = &signed.signing else {
        return None;
    };
    let mut rows = book.signed_rows(draft.get(EntryField::Supplier));
    rows.find(|own| own.id() == id).map(|own| own.row)
}

impl EntriesView {
    /// What was decided about a draft.
    pub(in crate::entries_page) fn signed_panel(
        &self,
        signed: &SignedDraft,
        cx: &Context<Self>,
    ) -> Div {
        let muted = cx.theme().muted_foreground;
        let what = match &signed.signing {
            Signing::Keeps(id) => format!(
                "Its row gets the number {id} and counts from now on. The old row of {id} is \
                 deleted. The file lists both under \"Changes\"."
            ),
            Signing::Becomes { number, replaces } => {
                let replaces = replaces.as_ref();
                let replaces = replaces.map(|id| format!(" {id} is cancelled."));
                format!(
                    "Its row counts from now on as {number}.{} The file lists the cells under \
                     \"Changes\".",
                    replaces.unwrap_or_default()
                )
            }
            Signing::Cancelled => {
                "Its row is deleted. The file lists it under \"Changes\".".to_owned()
            }
        };
        let list = self.list(cx);
        let drafts = list.drafts();
        let row = drafts.iter().find(|row| row.id() == signed.draft);
        // Without a draft nothing was replaced: only its number was forgotten.
        let row = row.filter(|row| row.get(EntryField::Signed) == "no");
        let supplier = row.map(|row| row.get(EntryField::Supplier));
        let open = list.open_siblings(&signed.draft);
        let rest = supplier.filter(|_| open == 0).and_then(|supplier| {
            if signed.signing == Signing::Cancelled {
                self.improbable_part(supplier, cx)
            } else {
                self.dropped_part(supplier, cx)
            }
        });
        let waits =
            (row.is_some() && open > 0 && signed.signing != Signing::Cancelled).then(|| {
                format!(
                    "{} of this contract still open. After the last one the app shows the rows \
                     that the new contract does not have.",
                    text::count(open, "draft")
                )
            });
        let own = signed.clone();
        let hints = list.signing_hints(signed);
        let warning = cx.theme().warning;
        v_flex()
            .p_4()
            .gap_3()
            .child(div().text_base().child(match signed.signing {
                Signing::Cancelled => format!("{} was cancelled", signed.draft),
                _ => format!("{} was signed", signed.draft),
            }))
            .child(what)
            .children(
                hints
                    .iter()
                    .map(|one| div().text_color(warning).child(one.to_string())),
            )
            .child(div().text_color(muted).child(
                "It leaves this list once a workbook in which it is done is opened here. Taking \
                 it back removes every listed change of these rows.",
            ))
            .child(
                h_flex().child(Button::new("sign-take-back").label("Take back").on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.take_back(&own, window, cx);
                    }),
                )),
            )
            .children(waits.map(|text| div().text_color(muted).child(text)))
            .children(rest)
    }

    /// The questions about a draft of the workbook.
    pub(in crate::entries_page) fn draft_panel(
        &self,
        index: usize,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let list = self.list(cx);
        let drafts = list.drafts();
        let row = *drafts.get(index)?;
        if let Some(signed) = list.signed_as(row.id()) {
            return Some(self.signed_panel(signed, cx));
        }
        let form = self
            .sign_form
            .as_ref()
            .filter(|form| form.draft == row.id())?;
        let book = list.book().ok()?;
        let theme = cx.theme();
        let (muted, warning) = (theme.muted_foreground, theme.warning);
        let (danger, border) = (theme.danger, theme.border);
        let grants = book.grants(row.id());
        let grants = grants.map_or_else(|| "unclear discount".to_owned(), |own| own.to_string());
        let head = v_flex()
            .gap_1()
            .child(div().text_base().child(row_name(row)))
            .child(div().text_color(muted).child(format!(
                "Row {} · {} · {grants}",
                row.row,
                row.get(EntryField::Supplier)
            )));
        let term = self.term(book, row);
        let panel = v_flex()
            .p_4()
            .gap_3()
            .child(head)
            .children(Self::still_counts(list, row, cx))
            .child(self.contract_words(book, row, term, cx));
        let signed = form.signed(cx);
        let problem = signed.as_ref().and_then(|signed| match &signed.signing {
            Signing::Becomes { number, .. } => list.number_problem(row.id(), number),
            Signing::Keeps(id) => list.kind_problem(id, book.signs_other_kind(signed, term)),
            Signing::Cancelled => None,
        });
        let changes = signed
            .as_ref()
            .map(|signed| book.sign(signed, term, self.today.day, list.invoiced()));
        let hints = signed.as_ref().map(|signed| list.signing_hints(signed));
        // Otherwise only its number was forgotten.
        let is_draft = row.get(EntryField::Signed) == "no";
        let is_ready = signed.is_some() && problem.is_none();
        let confirm = Button::new("sign-confirm")
            .primary()
            .label(if is_draft {
                "It is signed"
            } else {
                "Give it this number"
            })
            .disabled(!is_ready)
            .on_click(cx.listener(|this, _, window, cx| this.sign(window, cx)));
        let deleted = signed.as_ref().and_then(|own| old_row(own, row, book));
        let listed = changes.map(|changes| {
            v_flex()
                .gap_1()
                .pt_3()
                .border_t_1()
                .border_color(border)
                .child(div().text_color(muted).child("What changes"))
                .children(change_lines("sign-open-change", &changes, book))
                .children(deleted.map(|deleted| {
                    div()
                        .id("sign-deletes")
                        .test_support()
                        .child(format!("Then the old row {deleted} is deleted."))
                }))
        });
        Some(
            panel
                .child(Self::targets(form, list, book, row, cx))
                .children(
                    (form.target == Some(Target::Draft))
                        .then(|| Self::own_row(form, list, row, cx)),
                )
                .children(
                    problem.map(|problem| div().text_color(danger).child(problem.to_string())),
                )
                .children(
                    hints
                        .into_iter()
                        .flatten()
                        .map(|one| div().text_color(warning).child(one.to_string())),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(confirm)
                        .children(is_draft.then(|| Self::cancel_button(row, cx))),
                )
                .children(listed)
                .children(
                    is_draft
                        .then(|| {
                            let ticket = row.get(EntryField::Ticket);
                            self.replaced_part(row.get(EntryField::Supplier), ticket, cx)
                        })
                        .flatten(),
                ),
        )
    }

    /// Says at the top what the end of the panel asks about.
    fn still_counts(
        list: &EntryList,
        row: &EntryRow,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let count = list.replaceable(row.get(EntryField::Supplier)).len();
        let is_double = row.get(EntryField::Signed) == "no" && count > 0;
        let rows = text::count(count, "signed row");
        is_double.then(|| {
            div()
                .id("sign-still-counts")
                .test_support()
                .text_color(cx.theme().warning)
                .child(format!(
                    "Next to it {rows} of the supplier still count, see below."
                ))
        })
    }

    /// For a draft that was never signed.
    fn cancel_button(row: &EntryRow, cx: &Context<Self>) -> Button {
        let id = row.id().to_owned();
        Button::new("sign-cancelled")
            .ghost()
            .label("It was cancelled")
            .on_click(cx.listener(move |this, _, window, cx| {
                this.cancel_draft(&id, window, cx);
            }))
    }

    /// Whether the terms come from the signed contract or the draft.
    fn contract_words(
        &self,
        book: &EntryBook,
        row: &EntryRow,
        term: Option<(&Contract, &ContractTerm)>,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let (muted, warning) = (theme.muted_foreground, theme.warning);
        let Some((contract, term)) = term else {
            let is_loaded = self
                .contract
                .as_ref()
                .is_some_and(|own| own.supplier == row.get(EntryField::Supplier));
            return if is_loaded {
                div().text_color(warning).child(
                    "The contract shown has no condition that is clearly this one. Without it the \
                     draft's terms are used, so compare them yourself.",
                )
            } else {
                div().text_color(muted).child(
                    "The draft's terms are used. To compare them with the signed contract, open \
                     it with \"Contracts\" on the first page.",
                )
            };
        };
        let changes = book.changed_since_draft(row.id(), contract, term);
        if changes.is_empty() {
            return div()
                .text_color(muted)
                .child("The signed contract says the same as the draft.");
        }
        let differs = v_flex()
            .id("sign-differs")
            .test_support()
            .gap_1()
            .text_color(warning)
            .child("The signed contract differs from the draft and is used:")
            .children(change_lines("sign-open-difference", &changes, book));
        div().child(differs)
    }

    /// The rows that can count from now on.
    fn targets(
        form: &SignForm,
        list: &EntryList,
        book: &EntryBook,
        row: &EntryRow,
        cx: &Context<Self>,
    ) -> Div {
        let muted = cx.theme().muted_foreground;
        let same = free(list, book.same_named(row.id()));
        let similar = free(list, book.similar_named(row.id()));
        // One with another name that was not invoiced.
        let chosen = match &form.target {
            Some(Target::Row(id)) => list
                .book()
                .ok()
                .into_iter()
                .flat_map(|book| book.signed_rows(row.get(EntryField::Supplier)))
                .find(|own| own.id() == id && !same.contains(own) && !similar.contains(own)),
            _ => None,
        };
        let why = match (same.len(), similar.len()) {
            (1, _) => "A signed row has exactly this name, so the draft gets its number:",
            (0, 0) => "No signed row has this name, so the draft's row counts from now on:",
            (0, _) => "A signed row is only named alike. Is it the same condition?",
            _ => "Several signed rows have this name. Which one is it?",
        };
        let same = same.into_iter().map(|own| (own, ""));
        let rows = same.chain(similar.into_iter().map(|own| (own, ", named alike")));
        let rows = rows.chain(chosen.map(|own| (own, ", not invoiced")));
        let rows = rows.enumerate().map(|(place, (own, alike))| {
            let target = Target::Row(own.id().to_owned());
            let grants = book.grants(own.id());
            let grants = grants.map_or_else(String::new, |own| format!(" · {own}"));
            h_flex().child(
                Button::new(("sign-keep", place))
                    .small()
                    .label(format!("Keep {}{grants}{alike}", row_name(own)))
                    .selected(form.target.as_ref() == Some(&target))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_target(target.clone(), cx);
                    })),
            )
        });
        let own = Button::new("sign-new")
            .small()
            .label("Use the draft's row with a new number")
            .selected(form.target == Some(Target::Draft))
            .on_click(cx.listener(|this, _, _, cx| this.set_target(Target::Draft, cx)));
        v_flex()
            .gap_2()
            .child(div().text_color(muted).child(why))
            .children(rows)
            .child(h_flex().child(own))
    }

    /// The number of the draft's row and what it replaces.
    fn own_row(form: &SignForm, list: &EntryList, row: &EntryRow, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let line = |name: &'static str| {
            h_flex()
                .gap_2()
                .child(div().w_32().flex_none().text_color(muted).child(name))
        };
        let number = row.id().starts_with("Temp-").then(|| {
            line("Number").child(
                div()
                    .id("sign-number")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&form.number).small()),
            )
        });
        let replaces = Select::new(&form.replaces)
            .id("sign-replaces")
            .small()
            .search_placeholder("Search")
            .accessibility_label("Replaces");
        let chosen = form.replaces.read(cx).selected_value().cloned();
        // Nothing invoiced belongs to the old name.
        let kept = chosen.filter(|id| !id.is_empty() && list.was_invoiced(id) == Some(false));
        let kept = kept.map(|id| {
            let target = Target::Row(id.clone());
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_color(muted)
                        .child(format!("Nothing was invoiced for {id} this year.")),
                )
                .child(
                    h_flex().child(
                        Button::new("sign-keep-replaced")
                            .small()
                            .primary()
                            .label(format!("Keep {id} and delete its old row"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_target(target.clone(), cx);
                            })),
                    ),
                )
        });
        v_flex()
            .gap_1()
            .children(number)
            .child(line("Replaces").child(div().flex_1().min_w_0().child(replaces)))
            .children(kept)
    }
}
