//! What has to be done in the workbook about a contract's condition.

use gpui_kit::{
    Context, Div, ParentElement, Styled, Window,
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{
    CellChange, ContractCondition, ContractRow, EntryDraft, EntryField, MatchedRow, Matching,
    same_name,
};

use super::ContractsPage;
use crate::entries::EntryItem;

impl ContractsPage {
    /// Shows the list of what has to be entered.
    pub(super) fn show_entries(&mut self, cx: &mut Context<Self>) {
        self.shows_entries = true;
        cx.notify();
    }

    fn show_entry(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.entries.update(cx, |entries, cx| {
            entries.show(EntryItem::Entry(id), window, cx);
        });
        self.show_entries(cx);
    }

    /// Prefilled drafts for conditions of the contract.
    fn drafts<'a>(
        &self,
        conditions: impl IntoIterator<Item = &'a ContractCondition>,
        cx: &Context<Self>,
    ) -> Vec<(String, EntryDraft)> {
        let list = self.list(cx);
        let entries = self.entries.read(cx).list(cx);
        let (Some(contract), Some(supplier), Ok(book)) =
            (list.contract(), list.supplier().name(), entries.book())
        else {
            return Vec::new();
        };
        let conditions = conditions.into_iter();
        conditions
            .map(|condition| {
                let draft = book.prefill(contract, &condition.term, supplier);
                (condition.key.clone(), draft)
            })
            .collect()
    }

    fn enter(
        &mut self,
        drafts: Vec<(String, EntryDraft)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.entries
            .update(cx, |entries, cx| entries.add(drafts, window, cx));
        self.show_entries(cx);
    }

    /// The conditions without a row that are not entered yet.
    fn not_entered(&self, cx: &Context<Self>) -> Vec<ContractCondition> {
        let entries = self.entries.read(cx).list(cx);
        let missing = self.list(cx).missing().into_iter();
        missing
            .filter(|condition| entries.of_origin(&condition.key).is_none())
            .cloned()
            .collect()
    }

    /// The buttons for a condition that no row fits.
    pub(super) fn enter_steps(
        &self,
        index: usize,
        condition: &ContractCondition,
        cx: &Context<Self>,
    ) -> Div {
        let entries = self.entries.read(cx).list(cx);
        let steps = v_flex().gap_2();
        if entries.book().is_err() {
            return steps;
        }
        if let Some(id) = entries.of_origin(&condition.key) {
            return steps.child(Self::entered(id, cx));
        }
        // With similar rows, choosing one of them is likelier.
        let is_missing = matches!(condition.matching, Matching::None);
        let missing = if is_missing {
            self.not_entered(cx).len()
        } else {
            0
        };
        let one = Button::new("contracts-enter")
            .when(is_missing, ButtonVariants::primary)
            .label("Enter it as a new row")
            .on_click(cx.listener(move |this, _, window, cx| {
                let drafts = this.drafts(this.list(cx).condition(index), cx);
                this.enter(drafts, window, cx);
            }));
        let all = (missing > 1).then(|| {
            Button::new("contracts-enter-all")
                .label(format!("Enter all {missing} without a row"))
                .on_click(cx.listener(|this, _, window, cx| {
                    let missing = this.not_entered(cx);
                    let drafts = this.drafts(&missing, cx);
                    this.enter(drafts, window, cx);
                }))
        });
        steps.child(h_flex().gap_2().child(one).children(all))
    }

    /// Leads to a row that is already on the list.
    fn entered(id: i64, cx: &Context<Self>) -> Div {
        h_flex()
            .gap_3()
            .child("It is on the list \"New rows\".")
            .child(
                Button::new(("contracts-show-entry", id.unsigned_abs()))
                    .small()
                    .label("Show")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_entry(id, window, cx);
                    })),
            )
    }

    /// The cells of a row that the contract changes.
    fn changes(
        &self,
        condition: &ContractCondition,
        matched: &MatchedRow,
        cx: &Context<Self>,
    ) -> Vec<CellChange> {
        let list = self.list(cx);
        let entries = self.entries.read(cx).list(cx);
        let (Some(contract), Some(row), Ok(book)) =
            (list.contract(), list.row(matched.row), entries.book())
        else {
            return Vec::new();
        };
        let aspects: Vec<_> = matched.differences.iter().map(|one| one.aspect).collect();
        book.changes(row.row, contract, &condition.term, &aspects)
    }

    /// The buttons for a row that differs: with the same name its cells
    /// change, with another one a new row replaces it.
    pub(super) fn row_steps(
        &self,
        condition: &ContractCondition,
        matched: &MatchedRow,
        row: &ContractRow,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let entries = self.entries.read(cx).list(cx);
        // Changes are remembered by the number.
        if matched.differences.is_empty() || row.id.is_empty() || entries.book().is_err() {
            return None;
        }
        let steps = v_flex().gap_2();
        if let Some(id) = entries.replacing(&row.id) {
            return Some(steps.child(Self::entered(id, cx)));
        }
        let changes = self.changes(condition, matched, cx);
        if !changes.is_empty() && entries.has_changes(&changes) {
            return Some(steps.child("Its cells are on the list \"New rows\"."));
        }
        let is_same = same_name(&condition.term.name, &row.description);
        let replaced = row.id.clone();
        let own = condition.clone();
        let change = (!changes.is_empty()).then(|| {
            let button = Button::new(("contracts-change", matched.row))
                .small()
                .label("List the cells to change")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.entries
                        .update(cx, |entries, cx| entries.add_changes(&changes, cx));
                }));
            if is_same { button.primary() } else { button }
        });
        let replace = Button::new(("contracts-replace", matched.row))
            .small()
            .label("Replace it by a new row")
            .on_click(cx.listener(move |this, _, window, cx| {
                let mut drafts = this.drafts(Some(&own), cx);
                for (_, draft) in &mut drafts {
                    draft.set(EntryField::Replaces, &replaced);
                }
                this.enter(drafts, window, cx);
            }));
        let why = if is_same {
            "The name is the same, so the number stays and only its cells change."
        } else {
            "The names differ. If only the wording changed, change the cells. If it is a new \
             condition, replace the row: it is cancelled and the new one gets its own number."
        };
        let muted = cx.theme().muted_foreground;
        Some(
            steps
                .child(div().text_color(muted).child(why))
                .child(h_flex().gap_2().children(change).child(replace)),
        )
    }
}
