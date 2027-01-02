//! The tickets page: what has to be done about each ticket.

mod actions;
mod files;
mod header;
mod panel;
mod table;
mod years;

use anyhow::Result;
use gpui_kit::{
    App, AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{
        alert::Alert,
        input::{InputEvent, InputState},
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div,
};
use soda_core::TicketNotes;
use tracing::error;

use self::{files::Work, table::Lines};
use crate::{
    app::{SharedStore, Today},
    entries::EntryList,
    entries_page::EntriesView,
    open::ContractTicket,
    panel::beside,
    review::Closed,
    tickets::{TicketList, TicketTab, files::OpenedTickets},
};

/// The user wants to enter a ticket from its contracts.
#[derive(Debug, Clone)]
pub(crate) struct OpenContract(pub(crate) ContractTicket);

/// What the page says about the last step.
#[derive(Debug, Clone)]
enum Message {
    Error(SharedString),
    Note(SharedString),
}

/// The page.
pub(crate) struct TicketsPage {
    store: SharedStore,
    today: Today,
    /// Holds the tickets as its data source.
    table: Entity<TableState<Lines>>,
    /// What has to be entered into each workbook, the oldest first.
    entries: Vec<Entity<EntriesView>>,
    /// The one of them that is shown.
    current: usize,
    shows_entries: bool,
    selected: Option<String>,
    number: Entity<InputState>,
    comment: Entity<InputState>,
    response: Entity<InputState>,
    working: Option<Work>,
    message: Option<Message>,
    /// True if the colleagues' file would get old estimates and purchasers.
    is_stale: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Closed> for TicketsPage {}
impl EventEmitter<OpenContract> for TicketsPage {}

impl TicketsPage {
    /// The saved tickets next to one or two workbooks, the oldest first.
    pub(crate) fn open(
        opened: Vec<OpenedTickets>,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>> {
        let is_stale = opened.iter().any(|book| book.is_stale);
        let entries = opened.iter().map(|book| book.entries.clone()).collect();
        let entries = EntryList::open_all(entries, &mut store.borrow_mut())?;
        let mut list = TicketList::new(store.borrow().tickets()?, opened);
        remember_rows(&mut list, store, today)?;
        Ok(cx.new(|cx| {
            let mut page = Self::new(list, entries, store, today, window, cx);
            page.is_stale = is_stale;
            page
        }))
    }

    fn new(
        list: TicketList,
        entries: Vec<EntryList>,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lines = Lines::new(list, &entries);
        let entries = entries.into_iter();
        let entries: Vec<_> = entries
            .map(|entries| cx.new(|cx| EntriesView::new(entries, store, today, window, cx)))
            .collect();
        EntriesView::link(&entries, cx);
        let table = cx.new(|cx| {
            TableState::new(lines, window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let mut input =
            |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let number = input("Ticket number");
        let comment = input("Comment");
        let response = input("What was done about it?");
        let mut subscriptions = vec![
            cx.subscribe_in(&table, window, |this, table, event, window, cx| {
                if let TableEvent::SelectRow(place) = event
                    && let Some(key) = table.read(cx).delegate().at(*place).map(str::to_owned)
                    && this.selected.as_deref() != Some(&key)
                {
                    this.select(Some(key), window, cx);
                }
            }),
            // The buttons depend on the texts.
            cx.subscribe(&number, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(&response, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        // New rows and signed drafts change what has to be done.
        let views = entries.iter();
        subscriptions.extend(views.map(|view| cx.observe(view, |this, _, cx| this.refresh(cx))));
        Self {
            store: store.clone(),
            today,
            table,
            // The newest year is shown first.
            current: entries.len().saturating_sub(1),
            entries,
            shows_entries: false,
            selected: None,
            number,
            comment,
            response,
            working: None,
            message: None,
            is_stale: false,
            _subscriptions: subscriptions,
        }
    }

    fn list<'a>(&self, cx: &'a App) -> &'a TicketList {
        &self.table.read(cx).delegate().list
    }

    /// What has to be entered into each workbook, the oldest first.
    fn entry_lists(&self, cx: &App) -> Vec<EntryList> {
        let views = self.entries.iter();
        views.map(|view| view.read(cx).list(cx).clone()).collect()
    }

    /// The new rows that are shown.
    #[cfg(test)]
    pub(crate) fn entries(&self) -> Option<&Entity<EntriesView>> {
        self.entries.get(self.current)
    }

    /// The tickets in the list shown.
    #[cfg(test)]
    pub(crate) fn shown(&self, cx: &App) -> Vec<String> {
        let lines = self.table.read(cx).delegate();
        (0..)
            .map_while(|place| lines.at(place).map(str::to_owned))
            .collect()
    }

    /// Shows a ticket. A comment typed for the one before is kept.
    pub(crate) fn select(
        &mut self,
        key: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_comment(cx);
        let notes = key
            .as_ref()
            .and_then(|key| self.list(cx).saved().tickets.get(key).cloned())
            .unwrap_or_default();
        self.selected = key;
        self.comment.update(cx, |input, cx| {
            input.set_value(notes.comment, window, cx);
        });
        self.response.update(cx, |input, cx| {
            input.set_value(notes.response, window, cx);
        });
        cx.notify();
    }

    fn keep_comment(&mut self, cx: &mut Context<Self>) {
        let typed = self.comment.read(cx).value().trim().to_owned();
        if let Some(key) = self.selected.clone()
            && let Some(notes) = self.list(cx).saved().tickets.get(&key)
            && notes.comment != typed
        {
            let notes = TicketNotes {
                comment: typed,
                ..notes.clone()
            };
            self.save(&[(key, notes)], cx);
        }
    }

    /// Changes what is known about the selected ticket. Once it leaves the
    /// list, the next one is shown.
    fn change(
        &mut self,
        change: impl FnOnce(&mut TicketNotes),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        let Some(mut notes) = self.list(cx).saved().tickets.get(&key).cloned() else {
            return;
        };
        self.comment
            .read(cx)
            .value()
            .trim()
            .clone_into(&mut notes.comment);
        change(&mut notes);
        let place = self.table.read(cx).delegate().place(&key);
        if self.save(&[(key, notes)], cx) {
            self.go_on(place, window, cx);
        }
    }

    /// Shows the ticket at `place` if the selected one is no longer listed.
    fn go_on(&mut self, place: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.table.read(cx).delegate();
        let is_listed = |key: &String| lines.place(key).is_some();
        if self.selected.as_ref().is_some_and(is_listed) {
            return;
        }
        let place = place.map(|place| place.min(lines.len().saturating_sub(1)));
        let key = place.and_then(|place| lines.at(place)).map(str::to_owned);
        self.table
            .update(cx, |table, cx| match place.filter(|_| key.is_some()) {
                Some(place) => table.set_selected_row(place, cx),
                None => table.clear_selection(cx),
            });
        self.select(key, window, cx);
    }

    /// Remembers what is known about tickets.
    fn save(&mut self, tickets: &[(String, TicketNotes)], cx: &mut Context<Self>) -> bool {
        let own = tickets.iter().map(|(key, notes)| (key.as_str(), notes));
        let saved = self.store.borrow_mut().save_tickets(own);
        self.saved(saved, cx)
    }

    /// Shows what the database has after a change.
    fn saved(&mut self, result: Result<()>, cx: &mut Context<Self>) -> bool {
        match result.and_then(|()| self.store.borrow().tickets()) {
            Ok(saved) => {
                self.message = None;
                self.change_list(cx, |list| list.set_saved(saved));
                true
            }
            Err(error) => {
                self.fail(&error, cx);
                false
            }
        }
    }

    fn change_list(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut TicketList)) {
        self.table
            .update(cx, |table, _| change(&mut table.delegate_mut().list));
        self.refresh(cx);
    }

    /// Sorts the tickets into the lists once more.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let entries = self.entry_lists(cx);
        self.table.update(cx, |table, cx| {
            table.delegate_mut().refresh(&entries);
            table.refresh(cx);
        });
        cx.notify();
    }

    fn fail(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        error!(error = format!("{error:#}"), "the tickets page failed");
        self.message = Some(Message::Error(format!("{error:#}").into()));
        cx.notify();
    }

    fn show_tab(&mut self, tab: TicketTab, window: &mut Window, cx: &mut Context<Self>) {
        self.shows_entries = false;
        self.select(None, window, cx);
        let entries = self.entry_lists(cx);
        self.table.update(cx, |table, cx| {
            table.delegate_mut().show(tab, &entries);
            table.clear_selection(cx);
            table.refresh(cx);
        });
        cx.notify();
    }

    fn show_entries(&mut self, cx: &mut Context<Self>) {
        self.keep_comment(cx);
        self.shows_entries = true;
        cx.notify();
    }
}

/// Remembers which tickets have rows in the workbook.
fn remember_rows(list: &mut TicketList, store: &SharedStore, today: Today) -> Result<()> {
    let seen = list.seen(today.day);
    if !seen.is_empty() {
        let own = seen.iter().map(|(key, notes)| (key.as_str(), notes));
        store.borrow_mut().save_tickets(own)?;
        list.set_saved(store.borrow().tickets()?);
    }
    Ok(())
}

impl Render for TicketsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let alert = |id: &'static str, alert: Alert| div().id(id).test_support().child(alert);
        let message = self.message.clone().map(|message| match message {
            Message::Error(error) => {
                alert("tickets-error", Alert::error("tickets-error-text", error))
            }
            Message::Note(note) => alert("tickets-note", Alert::success("tickets-note-text", note)),
        });
        let page = v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(self.header(cx))
            .children((!self.shows_entries).then(|| self.bar(cx)))
            .children(message);
        if self.shows_entries {
            let shown = self.entries.get(self.current).cloned();
            return page.child(div().flex_1().min_h_0().children(shown));
        }
        let conflicts = self.conflicts(cx);
        let table = DataTable::new(&self.table).accessibility_label("Tickets");
        page.children(conflicts)
            .child(beside(table, "tickets-panel", self.panel(cx), cx))
    }
}
