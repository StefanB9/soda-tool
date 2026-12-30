//! What the user does about the selected ticket.

use anyhow::{Context as _, Result};
use gpui_kit::{Context, Window};
use soda_core::{Stage, TicketNotes};

use super::{OpenContract, TicketsPage, remember_rows};
use crate::{
    entries::EntryItem,
    entries_page::EntriesView,
    open::ContractTicket,
    tickets::{Conflict, TicketTab, open_drafts},
};

impl TicketsPage {
    /// Tracks a ticket of the export by its number.
    pub(super) fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.number.read(cx).value().trim().to_owned();
        let list = self.list(cx);
        let found = list.exported(&typed).map(str::to_owned);
        let key = found.with_context(|| {
            format!("The export has no ticket {typed}. Load a newer one if it is new.")
        });
        let key = match key {
            Ok(key) => key,
            Err(error) => return self.fail(&error, cx),
        };
        if !list.saved().tickets.contains_key(&key)
            && !self.save(&[(key.clone(), TicketNotes::default())], cx)
        {
            return;
        }
        if let Err(error) = self.remember_rows(cx) {
            return self.fail(&error, cx);
        }
        self.number
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.show(&key, window, cx);
    }

    pub(super) fn remember_rows(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let mut list = self.list(cx).clone();
        remember_rows(&mut list, &self.store, self.today)?;
        self.change_list(cx, |own| *own = list);
        Ok(())
    }

    /// Shows a ticket in its list.
    pub(crate) fn show(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.entry_list(cx).clone();
        let Some(tab) = self
            .list(cx)
            .ticket(key, &entries)
            .map(|ticket| TicketTab::of(ticket.todo))
        else {
            return;
        };
        self.show_tab(tab, window, cx);
        if let Some(place) = self.table.read(cx).delegate().place(key) {
            self.table
                .update(cx, |table, cx| table.set_selected_row(place, cx));
        }
        self.select(Some(key.to_owned()), window, cx);
    }

    /// Opens a new row for the selected ticket.
    pub(super) fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.entry_list(cx).clone();
        let key = self.selected.clone();
        let draft = key.and_then(|key| self.list(cx).draft(&key, &entries));
        if let Some(draft) = draft {
            self.entries.update(cx, |view, cx| {
                view.add(vec![(String::new(), draft)], window, cx);
            });
            self.show_entries(cx);
        }
    }

    /// Asks for the contracts of the selected ticket.
    pub(super) fn enter_contract(&mut self, cx: &mut Context<Self>) {
        self.keep_comment(cx);
        let Some(key) = self.selected.clone() else {
            return;
        };
        let exported = self.list(cx).saved().export.get(&key);
        let is_signed =
            exported.is_some_and(|own| matches!(own.stage(), Stage::Signed | Stage::Closed));
        cx.emit(OpenContract(ContractTicket {
            key,
            is_unsigned: !is_signed,
        }));
    }

    /// Opens a draft of the workbook to say that it is signed.
    pub(super) fn open_draft(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.entry_list(cx).draft_with(id) {
            self.entries.update(cx, |view, cx| {
                view.show(EntryItem::Draft(index), window, cx);
            });
            self.show_entries(cx);
        }
    }

    /// The selected ticket was cancelled: its drafts have to go.
    pub(super) fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut entries = self.entry_list(cx).clone();
        let key = self.selected.clone();
        let list = self.list(cx);
        let ticket = key.and_then(|key| list.ticket(&key, &entries));
        let drafts: Vec<_> = ticket
            .iter()
            .flat_map(|ticket| open_drafts(ticket, &entries))
            .map(|row| row.id.clone())
            .collect();
        for draft in &drafts {
            let saved = entries.cancel_draft(draft, &mut self.store.borrow_mut());
            if let Err(error) = saved {
                return self.fail(&error, cx);
            }
        }
        self.entries.update(cx, EntriesView::reload);
        self.change(|notes| notes.cancelled = Some(true), window, cx);
    }

    /// Answers a finding.
    pub(super) fn answer(&mut self, response: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (response, day) = (response.trim().to_owned(), self.today.day);
        if !response.is_empty() {
            self.change(
                |notes| {
                    notes.response = response;
                    notes.responded = Some(day);
                },
                window,
                cx,
            );
        }
    }

    /// Decides about a check that a file has otherwise.
    pub(super) fn settle(&mut self, conflict: &Conflict, takes_file: bool, cx: &mut Context<Self>) {
        if takes_file && let Some(notes) = self.list(cx).saved().tickets.get(&conflict.key) {
            let mut notes = notes.clone();
            if let Some(own) = notes.checks.get_mut(conflict.place) {
                *own = Some(conflict.read.clone());
            }
            if !self.save(&[(conflict.key.clone(), notes)], cx) {
                return;
            }
        }
        self.change_list(cx, |list| list.settle(conflict));
    }
}
