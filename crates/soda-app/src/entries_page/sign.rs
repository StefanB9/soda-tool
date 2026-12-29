//! What becomes of a draft of the workbook that was signed.

mod panel;

use gpui_kit::{
    AppContext, Context, Entity, SharedString, Subscription, Window,
    component::{
        input::{InputEvent, InputState},
        searchable_list::SearchableListItem,
        select::{SearchableVec, SelectEvent, SelectState},
    },
};
use soda_core::{
    Contract, ContractTerm, EntryBook, EntryField, EntryRow, PlannedChange, SignedDraft, Signing,
};

use super::EntriesView;
use crate::entries::{EntryItem, EntryList};

/// A signed contract to compare drafts with.
#[derive(Debug, Clone)]
pub(crate) struct SignedContract {
    pub(crate) contract: Contract,
    /// The workbook's name of its supplier.
    pub(crate) supplier: String,
}

/// Which row counts from now on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// The signed row with this number.
    Row(String),
    /// The draft's own one.
    Draft,
}

/// A row that the draft can replace; "" for none.
#[derive(Debug, Clone)]
struct Replaced {
    title: SharedString,
    id: String,
}

impl SearchableListItem for Replaced {
    type Value = String;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &String {
        &self.id
    }
}

/// The answers about one draft.
pub(super) struct SignForm {
    draft: String,
    target: Option<Target>,
    number: Entity<InputState>,
    replaces: Entity<SelectState<SearchableVec<Replaced>>>,
    _subscriptions: [Subscription; 2],
}

fn row_name(row: &EntryRow) -> String {
    format!("{} · {}", row.id(), row.get(EntryField::Description))
}

impl SignForm {
    /// The likeliest answers for a draft of the workbook.
    pub(super) fn new(
        index: usize,
        list: &EntryList,
        window: &mut Window,
        cx: &mut Context<EntriesView>,
    ) -> Option<Self> {
        let book = list.book().ok()?;
        let drafts = list.drafts();
        let row = drafts.get(index)?;
        let same = free(list, book.same_named(row.id()));
        let similar = free(list, book.similar_named(row.id()));
        // The user chooses if more than one answer makes sense.
        let target = match (same.as_slice(), similar.as_slice()) {
            ([one], _) => Some(Target::Row(one.id().to_owned())),
            ([], []) => Some(Target::Draft),
            _ => None,
        };
        let number = list.signed_number(row.id()).unwrap_or_default();
        let number = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("WKZ- or BON- and four digits")
                .default_value(number)
        });
        let others = book.signed_rows(row.get(EntryField::Supplier));
        let others = free(list, others.collect()).into_iter();
        let others = others.filter(|other| other.id() != row.id());
        let none = Replaced {
            title: "None".into(),
            id: String::new(),
        };
        let choices: Vec<Replaced> = std::iter::once(none)
            .chain(others.map(|other| Replaced {
                title: row_name(other).into(),
                id: other.id().to_owned(),
            }))
            .collect();
        let replaces = cx.new(|cx| {
            let mut state =
                SelectState::new(SearchableVec::new(choices), None, window, cx).searchable(true);
            state.set_selected_value(&String::new(), window, cx);
            state
        });
        let subscriptions = [
            cx.subscribe(&number, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(
                &replaces,
                |_, _, _: &SelectEvent<SearchableVec<Replaced>>, cx| cx.notify(),
            ),
        ];
        Some(Self {
            draft: row.id().to_owned(),
            target,
            number,
            replaces,
            _subscriptions: subscriptions,
        })
    }

    /// What the answers mean; `None` if one is missing.
    fn signed(&self, cx: &gpui_kit::App) -> Option<SignedDraft> {
        let signing = match self.target.clone()? {
            Target::Row(id) => Signing::Keeps(id),
            Target::Draft => {
                let replaced = self.replaces.read(cx).selected_value().cloned();
                Signing::Becomes {
                    number: self.number.read(cx).value().trim().to_owned(),
                    replaces: replaced.filter(|id| !id.is_empty()),
                }
            }
        };
        Some(SignedDraft {
            draft: self.draft.clone(),
            signing,
        })
    }
}

/// The rows that no other signed draft changes.
fn free<'a>(list: &EntryList, rows: Vec<&'a EntryRow>) -> Vec<&'a EntryRow> {
    let rows = rows.into_iter();
    rows.filter(|row| !list.is_taken(row.id())).collect()
}

impl EntriesView {
    /// Takes the contract that is shown, if it is signed.
    pub(crate) fn set_contract(
        &mut self,
        contract: Option<SignedContract>,
        cx: &mut Context<Self>,
    ) {
        self.contract = contract;
        cx.notify();
    }

    /// What the signed contract says about a draft.
    fn term<'a>(
        &'a self,
        book: &EntryBook,
        row: &EntryRow,
    ) -> Option<(&'a Contract, &'a ContractTerm)> {
        let own = self.contract.as_ref()?;
        let is_own = own.supplier == row.get(EntryField::Supplier);
        let term = book.term_of(row.id(), &own.contract).filter(|_| is_own)?;
        Some((&own.contract, term))
    }

    /// Chooses the row that the draft shown replaces.
    #[cfg(test)]
    pub(crate) fn set_replaced(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &self.sign_form {
            form.replaces.update(cx, |state, cx| {
                state.set_selected_value(&id.to_owned(), window, cx);
                cx.notify();
            });
            cx.notify();
        }
    }

    fn set_target(&mut self, target: Target, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.sign_form {
            form.target = Some(target);
            cx.notify();
        }
    }

    /// Remembers the answers and goes on to the supplier's next draft.
    fn sign(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let signed = self.sign_form.as_ref().and_then(|form| form.signed(cx));
        let list = self.list(cx);
        let (Some(signed), Ok(book)) = (signed, list.book()) else {
            return;
        };
        let drafts = list.drafts();
        let Some(row) = drafts.iter().find(|row| row.id() == signed.draft) else {
            return;
        };
        let changes = book.sign(&signed, self.term(book, row), self.today.day);
        let changes: Vec<PlannedChange> = changes.iter().map(PlannedChange::from).collect();
        let supplier = row.get(EntryField::Supplier);
        let next = drafts.iter().position(|own| {
            let is_open = own.id() != signed.draft && list.signed_as(own.id()).is_none();
            is_open && own.get(EntryField::Supplier) == supplier
        });
        let saved = self.store.borrow_mut().save_signed_draft(&signed, &changes);
        let is_saved = saved.is_ok();
        self.saved(saved, cx);
        if let Some(next) = next.filter(|_| is_saved) {
            self.show(EntryItem::Draft(next), window, cx);
        }
    }

    /// Lists the row of a draft that was never signed for deletion.
    pub(super) fn cancel_draft(
        &mut self,
        draft: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cancelled = SignedDraft {
            draft: draft.to_owned(),
            signing: Signing::Cancelled,
        };
        let saved = self.store.borrow_mut().save_signed_draft(&cancelled, &[]);
        self.saved(saved, cx);
        if let Some(index) = self.list(cx).draft_with(draft) {
            self.show(EntryItem::Draft(index), window, cx);
        }
    }

    pub(super) fn take_back(
        &mut self,
        signed: &SignedDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let taken = self.store.borrow_mut().take_back_signed_draft(signed);
        self.saved(taken, cx);
        if let Some(index) = self.list(cx).draft_with(&signed.draft) {
            self.show(EntryItem::Draft(index), window, cx);
        }
    }

    /// Lists the cells that cancel a row.
    fn cancel_row(&mut self, id: &str, cx: &mut Context<Self>) {
        let changes = self
            .list(cx)
            .book()
            .map(|book| book.cancel(id, self.today.day));
        self.add_changes(&changes.unwrap_or_default(), cx);
    }
}
