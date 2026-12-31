//! The contracts page: each condition of a contract next to the workbook.

mod columns;
mod enter;
mod header;
mod panel;
mod supplier;
mod table;
mod ticket;
mod years;

use std::collections::BTreeSet;

use anyhow::Result;
use gpui_kit::{
    App, AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{
        alert::Alert,
        input::{InputEvent, InputState},
        searchable_list::SearchableListItem,
        select::{SearchableVec, SelectEvent, SelectState},
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div,
};
use soda_core::TicketNotes;
use soda_store::ContractNote;
use tracing::error;

use self::{supplier::NewSupplier, table::Items};
use crate::{
    app::{SharedStore, Today},
    contracts::{ContractItem, ContractList, ContractTab, Supplier},
    entries::EntryList,
    entries_page::EntriesView,
    panel::beside,
    review::Closed,
};

/// Something to choose from a list.
#[derive(Debug, Clone)]
struct Choice {
    title: SharedString,
    value: String,
}

impl SearchableListItem for Choice {
    type Value = String;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &String {
        &self.value
    }
}

type ChoiceState = Entity<SelectState<SearchableVec<Choice>>>;

/// The page.
pub(crate) struct ContractsPage {
    store: SharedStore,
    today: Today,
    /// Holds the contracts as its data source.
    table: Entity<TableState<Items>>,
    /// What has to be entered.
    entries: Entity<EntriesView>,
    /// The same for the other year, if both workbooks are open.
    other: Option<(ContractList, Entity<EntriesView>)>,
    /// The years that the user chose for the contract shown.
    chosen: Option<Vec<u16>>,
    shows_entries: bool,
    supplier: ChoiceState,
    /// Another row for the selected condition.
    row: Option<(ChoiceState, Subscription)>,
    /// Why the selected difference is fine.
    note: Entity<InputState>,
    selected: Option<ContractItem>,
    error: Option<SharedString>,
    supplier_chosen: Subscription,
    /// The name of a supplier that the workbook does not know.
    new_supplier: Option<NewSupplier>,
    /// The ticket that the contracts belong to and what is known about it.
    ticket: Option<(String, TicketNotes)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Closed> for ContractsPage {}

impl ContractsPage {
    /// The first of some contracts next to a workbook, and maybe to that of
    /// the year before.
    pub(crate) fn new(
        (list, entries): (ContractList, EntryList),
        year_before: Option<(ContractList, EntryList)>,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (supplier, supplier_chosen) = Self::supplier_choice(&list, window, cx);
        let shows_entries = list.files().is_empty();
        let entries = cx.new(|cx| EntriesView::new(entries, store, today, window, cx));
        let other = year_before.map(|(list, entries)| {
            let entries = cx.new(|cx| EntriesView::new(entries, store, today, window, cx));
            (list, entries)
        });
        if let Some((_, last)) = &other {
            EntriesView::link(&[last.clone(), entries.clone()], cx);
        }
        let table = cx.new(|cx| {
            TableState::new(Items::new(list), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let note = cx.new(|cx| InputState::new(window, cx).placeholder("Why is this fine?"));
        let mut subscriptions = vec![
            // The header counts them.
            cx.observe(&entries, |_, _, cx| cx.notify()),
            cx.subscribe_in(&table, window, |this, table, event, window, cx| {
                if let TableEvent::SelectRow(place) = event
                    && let Some(item) = table.read(cx).delegate().at(*place)
                {
                    this.select(item, window, cx);
                }
            }),
            // The button depends on the text.
            cx.subscribe(&note, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        if let Some((_, last)) = &other {
            subscriptions.push(cx.observe(last, |_, _, cx| cx.notify()));
        }
        Self {
            store: store.clone(),
            today,
            table,
            entries,
            other,
            chosen: None,
            shows_entries,
            supplier,
            row: None,
            note,
            selected: None,
            error: None,
            supplier_chosen,
            new_supplier: None,
            ticket: None,
            _subscriptions: subscriptions,
        }
    }

    fn choice(
        choices: Vec<Choice>,
        chosen: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ChoiceState {
        cx.new(|cx| {
            let mut state =
                SelectState::new(SearchableVec::new(choices), None, window, cx).searchable(true);
            if let Some(chosen) = chosen {
                state.set_selected_value(&chosen, window, cx);
            }
            state
        })
    }

    fn list<'a>(&self, cx: &'a App) -> &'a ContractList {
        &self.table.read(cx).delegate().list
    }

    /// What has to be entered.
    #[cfg(test)]
    pub(crate) fn entries(&self) -> &Entity<EntriesView> {
        &self.entries
    }

    /// The range and currency of each condition.
    #[cfg(test)]
    pub(crate) fn ranges(&self, cx: &App) -> Vec<String> {
        let conditions = self.list(cx).conditions().iter();
        conditions
            .map(|condition| {
                let range = condition.term.range.as_deref().unwrap_or("-");
                format!("{range} {}", condition.term.currency)
            })
            .collect()
    }

    /// The conditions' names as the list shows them.
    #[cfg(test)]
    pub(crate) fn names(&self, cx: &App) -> Vec<String> {
        self.list(cx).conditions().iter().map(table::name).collect()
    }

    /// What is selected.
    #[cfg(test)]
    pub(crate) fn selected(&self) -> Option<ContractItem> {
        self.selected
    }

    /// What stands at `place` of the list shown.
    #[cfg(test)]
    pub(crate) fn at(&self, place: usize, cx: &App) -> Option<ContractItem> {
        self.table.read(cx).delegate().at(place)
    }

    /// Shows something, with the note a condition has.
    pub(crate) fn select(
        &mut self,
        item: ContractItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = Some(item);
        let list = self.list(cx);
        let mut note = String::new();
        let mut rows = None;
        if let ContractItem::Condition(index) = item
            && let Some(condition) = list.condition(index)
        {
            note = list
                .note(condition)
                .map_or_else(String::new, |note| note.note.clone());
            let own = ContractList::rows_of(condition);
            let own: Vec<_> = own.into_iter().filter_map(|row| list.row(row)).collect();
            let others = list.supplier_rows().into_iter();
            let others: Vec<Choice> = others
                .filter(|row| !own.contains(row))
                .map(|row| Choice {
                    title: table::row_name(row).into(),
                    value: row.member(),
                })
                .collect();
            rows = Some((index, others));
        }
        self.note
            .update(cx, |input, cx| input.set_value(note, window, cx));
        self.row = rows.map(|(index, others)| {
            let state = Self::choice(others, None, window, cx);
            let subscription =
                cx.subscribe_in(&state, window, move |this, _, event, window, cx| {
                    if let SelectEvent::Confirm(Some(member)) = event {
                        this.set_row(index, member, true, window, cx);
                    }
                });
            (state, subscription)
        });
        cx.notify();
    }

    fn show_tab(&mut self, tab: ContractTab, cx: &mut Context<Self>) {
        self.shows_entries = false;
        self.change_table(cx, |items| items.set_tab(tab));
    }

    /// Shows the contract again, at the next condition without a row.
    fn show_contract(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = match self.selected {
            Some(ContractItem::Condition(index)) => Some(index),
            _ => None,
        };
        let next = self.next_to_enter(last, cx);
        self.show_tab(ContractTab::Open, cx);
        let Some(item) = next.map(ContractItem::Condition) else {
            return;
        };
        if let Some(place) = self.table.read(cx).delegate().place(item) {
            self.table
                .update(cx, |table, cx| table.set_selected_row(place, cx));
        }
        self.select(item, window, cx);
    }

    fn show_file(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.change_table(cx, |items| {
            items.list.show(file);
            items.refresh();
        });
        self.renew_supplier(window, cx);
        self.chosen = None;
        self.show_only_year(window, cx);
    }

    /// Remembers whether the contract shown is signed.
    fn set_signed(&mut self, is_signed: bool, cx: &mut Context<Self>) {
        let Some(name) = self.list(cx).file_name().map(str::to_owned) else {
            return;
        };
        let saved = self.store.borrow().save_contract_signed(&name, is_signed);
        self.changed(saved, cx);
    }

    /// Changes what the table shows; nothing stays selected.
    fn change_table(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Items)) {
        self.selected = None;
        self.row = None;
        self.table.update(cx, |table, cx| {
            change(table.delegate_mut());
            table.clear_selection(cx);
            table.refresh(cx);
        });
        cx.notify();
    }

    /// Remembers that a row belongs to a condition or does not.
    pub(crate) fn set_row(
        &mut self,
        index: usize,
        member: &str,
        belongs: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let members = self.list(cx).members_with(index, member, belongs);
        self.save_rows(index, &members, window, cx);
    }

    fn save_rows(
        &mut self,
        index: usize,
        members: &BTreeSet<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = self.list(cx).condition(index);
        let Some(key) = key.map(|condition| condition.key.clone()) else {
            return;
        };
        let year = self.list(cx).year();
        let saved = self
            .store
            .borrow_mut()
            .save_contract_rows(year, &key, members);
        self.changed(saved, cx);
        // The user sees at once what the row says.
        self.select(ContractItem::Condition(index), window, cx);
    }

    /// Accepts what is still open about a condition.
    fn accept(&mut self, index: usize, cx: &mut Context<Self>) {
        let note = ContractNote {
            note: self.note.read(cx).value().trim().to_owned(),
            day: self.today.day,
        };
        if note.note.is_empty() {
            return;
        }
        let year = self.list(cx).year();
        let saved = self
            .findings(index, cx)
            .iter()
            .try_for_each(|key| self.store.borrow().save_contract_note(year, key, &note));
        self.changed(saved, cx);
    }

    fn undo(&mut self, index: usize, cx: &mut Context<Self>) {
        let year = self.list(cx).year();
        let undone = self
            .findings(index, cx)
            .iter()
            .try_for_each(|key| self.store.borrow().forget_contract_note(year, key));
        self.changed(undone, cx);
    }

    fn findings(&self, index: usize, cx: &App) -> Vec<String> {
        let list = self.list(cx);
        let condition = list.condition(index);
        let findings = condition.and_then(|condition| list.findings(condition));
        findings.unwrap_or_default()
    }

    /// Shows what the database has after a change.
    fn changed(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        let year = self.list(cx).year();
        match result.and_then(|()| self.store.borrow().contract_decisions(year)) {
            Ok(decisions) => {
                self.error = None;
                self.change_table(cx, |items| {
                    items.list.set_decisions(decisions);
                    items.refresh();
                });
            }
            Err(error) => {
                error!(error = format!("{error:#}"), "the contracts page failed");
                self.error = Some(format!("{error:#}").into());
                cx.notify();
            }
        }
    }
}

impl Render for ContractsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let alert = |id: &'static str, alert: Alert| div().id(id).test_support().child(alert);
        let error = self.error.clone();
        let error = error.map(|error| {
            alert(
                "contracts-error",
                Alert::error("contracts-error-text", error),
            )
        });
        let page = v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(self.header(cx))
            .children(error);
        if self.shows_entries {
            let entries = div().flex_1().min_h_0().child(self.entries.clone());
            return page.child(entries);
        }
        let page = page
            .child(self.files(cx))
            .children(self.ticket_line(cx))
            .children(self.years_line(cx));
        let list = self.list(cx);
        let Some(contract) = list.contract().cloned() else {
            let problem = list.problem().unwrap_or("no contract was chosen");
            let text = format!("Not compared: {problem}. Please check this contract by hand.");
            return page.child(alert(
                "contracts-problem",
                Alert::error("contracts-problem-text", text),
            ));
        };
        let page = page
            .child(self.contract_line(&contract, cx))
            .children(self.new_supplier_line(cx))
            .children(self.no_rows_line(cx))
            .child(self.signed_line(cx));
        let nothing = if self.list(cx).supplier() == &Supplier::Unknown {
            Some(
                "Choose the supplier to compare the contract with its rows. If the list does not \
                 have it, click \"New supplier…\".",
            )
        } else if contract.terms.is_empty() {
            Some("No off-invoice condition was found. Please check this contract by hand.")
        } else {
            None
        };
        if let Some(nothing) = nothing {
            let own = Alert::warning("contracts-nothing-text", nothing);
            return page.child(alert("contracts-nothing", own));
        }
        let table = DataTable::new(&self.table).accessibility_label("Conditions of the contract");
        page.child(beside(table, "contracts-panel", self.panel(cx), cx))
    }
}
