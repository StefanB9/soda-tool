//! What has to be done in the workbook about a contract's condition.

use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{
    Aspect, CellChange, ContractCondition, ContractDifference, ContractRow, EntryDraft, EntryField,
    MatchedRow, Matching, same_name,
};

use super::ContractsPage;
use crate::{contracts::ContractList, entries::EntryItem, entries_page::SignedContract};

impl ContractsPage {
    /// Shows the list of what has to be entered.
    pub(super) fn show_entries(&mut self, cx: &mut Context<Self>) {
        let list = self.list(cx);
        let supplier = list.supplier().name().filter(|_| !list.is_unsigned());
        let contract = list.contract().zip(supplier);
        let contract = contract.map(|(contract, supplier)| SignedContract {
            contract: contract.clone(),
            supplier: supplier.to_owned(),
            mentioned: list.mentioned(),
        });
        self.entries
            .update(cx, |entries, cx| entries.set_contract(contract, cx));
        self.shows_entries = true;
        cx.notify();
    }

    fn show_entry(&mut self, item: EntryItem, window: &mut Window, cx: &mut Context<Self>) {
        self.entries.update(cx, |entries, cx| {
            entries.show(item, window, cx);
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
        let names = list.other_titles();
        conditions
            .map(|condition| {
                let mut draft = book.prefill(contract, &condition.term, supplier);
                let names = names.iter().copied();
                let names = names.chain(entries.names_of(supplier, &condition.key));
                book.name_apart(&mut draft, contract, &condition.term, names);
                if list.is_unsigned() {
                    draft.set(EntryField::Signed, "no");
                }
                if let Some((ticket, _)) = &self.ticket {
                    draft.set(EntryField::Ticket, ticket);
                }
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
        let years = self.for_years(cx);
        self.entries
            .update(cx, |entries, cx| entries.add(drafts, &years, window, cx));
        self.remember_years(cx);
        self.show_entries(cx);
    }

    /// The conditions of an unsigned contract that have no draft.
    pub(super) fn not_drafted(&self, cx: &Context<Self>) -> Vec<ContractCondition> {
        let list = self.list(cx);
        let entries = self.entries.read(cx).list(cx);
        let (Some(contract), Ok(book)) = (list.contract(), entries.book()) else {
            return Vec::new();
        };
        let supplier = list.supplier().name();
        let drafts = entries.drafts().into_iter();
        let drafts = drafts.filter(|row| Some(row.get(EntryField::Supplier)) == supplier);
        let drafted: Vec<_> = drafts
            .filter_map(|row| book.term_of(row.id(), contract))
            .collect();
        list.conditions()
            .iter()
            .filter(|condition| entries.of_origin(&condition.key).is_none())
            .filter(|condition| !drafted.contains(&&condition.term))
            .filter(|condition| {
                let rows = ContractList::rows_of(condition).into_iter();
                let mut rows = rows.filter_map(|row| list.row(row));
                !rows.any(|row| entries.draft_with(&row.id).is_some())
            })
            .cloned()
            .collect()
    }

    pub(super) fn enter_drafts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let missing = self.not_drafted(cx);
        let drafts = self.drafts(&missing, cx);
        self.enter(drafts, window, cx);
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

    /// The next condition behind `last` that needs a row, or else the first
    /// one.
    pub(super) fn next_to_enter(&self, last: Option<usize>, cx: &Context<Self>) -> Option<usize> {
        let missing = self.not_entered(cx);
        let conditions = self.list(cx).conditions().iter().enumerate();
        let open: Vec<usize> = conditions
            .filter(|(_, own)| missing.iter().any(|one| one.key == own.key))
            .map(|(index, _)| index)
            .collect();
        let next = open.iter().find(|index| Some(**index) > last);
        next.or(open.first()).copied()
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
                        this.show_entry(EntryItem::Entry(id), window, cx);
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
        let aspects = matched.differences.iter().map(|one| one.aspect);
        // A draft stays one.
        let aspects = aspects.filter(|own| !list.is_unsigned() || *own != Aspect::Counts);
        let aspects: Vec<_> = aspects.collect();
        book.changes(
            row.row,
            contract,
            &condition.term,
            &aspects,
            entries.invoiced(),
        )
    }

    /// The button for a draft whose contract is signed now.
    fn draft_steps(draft: usize, row: usize, cx: &Context<Self>) -> Div {
        v_flex()
            .gap_2()
            .child(div().text_color(cx.theme().muted_foreground).child(
                "This row is a draft. If this contract is signed, choose what becomes of it.",
            ))
            .child(
                h_flex().child(
                    Button::new(("contracts-now-signed", row))
                        .small()
                        .primary()
                        .label("Now signed…")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.show_entry(EntryItem::Draft(draft), window, cx);
                        })),
                ),
            )
    }

    /// The button for a signed row whose new contract is not signed yet.
    fn new_draft_steps(
        &self,
        condition: &ContractCondition,
        row: usize,
        cx: &Context<Self>,
    ) -> Div {
        let entries = self.entries.read(cx).list(cx);
        let steps = v_flex().gap_2();
        if let Some(id) = entries.of_origin(&condition.key) {
            return steps.child(Self::entered(id, cx));
        }
        let own = condition.clone();
        steps
            .child(
                div().text_color(cx.theme().muted_foreground).child(
                    "This row is signed and stays as it is until the new contract is signed.",
                ),
            )
            .child(
                h_flex().child(
                    Button::new(("contracts-enter-draft", row))
                        .small()
                        .label("Enter it as a draft")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let drafts = this.drafts(Some(&own), cx);
                            this.enter(drafts, window, cx);
                        })),
                ),
            )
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
        let is_unsigned = self.list(cx).is_unsigned();
        let draft = entries.draft_with(&row.id).filter(|_| !row.id.is_empty());
        if let Some(draft) = draft.filter(|_| !is_unsigned) {
            return Some(Self::draft_steps(draft, matched.row, cx));
        }
        if draft.is_none() && is_unsigned && entries.book().is_ok() {
            return Some(self.new_draft_steps(condition, matched.row, cx));
        }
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
        // A draft of a contract that is not signed only gets other cells.
        let is_same = draft.is_some() || same_name(&condition.term.name, &row.description);
        let has_kind = |one: &ContractDifference| one.aspect == Aspect::Kind;
        let changes_kind = draft.is_none() && matched.differences.iter().any(has_kind);
        let problem = entries.kind_problem(&row.id, changes_kind);
        let is_blocked = problem.is_some();
        let replaced = row.id.clone();
        let own = condition.clone();
        let change = (!changes.is_empty()).then(|| {
            let button = Button::new(("contracts-change", matched.row))
                .small()
                .label("List the cells to change")
                .disabled(is_blocked)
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
        // Nothing invoiced belongs to the old name.
        let was_invoiced = entries.was_invoiced(&row.id);
        let can_keep = !is_same && was_invoiced == Some(false);
        let keep = can_keep.then(|| {
            let (kept, own) = (row.id.clone(), condition.clone());
            Button::new(("contracts-keep-number", matched.row))
                .small()
                .primary()
                .label(format!("New condition, keep {kept}"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let mut drafts = this.drafts(Some(&own), cx);
                    for (_, draft) in &mut drafts {
                        draft.set(EntryField::Number, &kept);
                        draft.set(EntryField::Replaces, &kept);
                    }
                    this.enter(drafts, window, cx);
                }))
        });
        let why = if draft.is_some() {
            "This row is the draft. Its cells change until the contract is signed."
        } else if is_same {
            "The name is the same, so the number stays and only its cells change."
        } else if can_keep {
            "The names differ, but nothing was invoiced for this number this year. A new condition \
             can keep it and overwrites the row. If only the wording changed, change the cells."
        } else {
            "The names differ. If only the wording changed, change the cells. If it is a new \
             condition, replace the row: it is cancelled and the new one gets its own number."
        };
        let muted = cx.theme().muted_foreground;
        Some(
            steps
                .child(div().text_color(muted).child(why))
                .children(problem.map(|problem| {
                    div()
                        .id("contracts-kind-problem")
                        .test_support()
                        .text_color(cx.theme().warning)
                        .child(problem.to_string())
                }))
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .children(keep)
                        .children(change)
                        .children(draft.is_none().then_some(replace)),
                ),
        )
    }
}
