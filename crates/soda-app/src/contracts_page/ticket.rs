//! The ticket that the contracts belong to.

use anyhow::Result;
use gpui_kit::{
    Context, Div, ParentElement, Styled, Window,
    component::{ActiveTheme, h_flex},
    div,
};
use soda_core::{EntryBook, NoEntry, TicketLinks, TicketNotes};
use tracing::error;

use super::ContractsPage;
use crate::{no_entry::no_entry_buttons, ticket_link::ticket_link};

impl ContractsPage {
    /// New rows get this ticket.
    pub(crate) fn set_ticket(
        &mut self,
        ticket: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.ticket = match ticket {
            Some(key) => {
                let notes = self.store.borrow().tickets()?.tickets.remove(&key);
                Some((key, notes.unwrap_or_default()))
            }
            None => None,
        };
        self.show_only_year(window, cx);
        Ok(())
    }

    /// Whether the ticket has anything to enter: that is often only clear once
    /// the contract was read.
    pub(super) fn ticket_line(&self, cx: &Context<Self>) -> Option<Div> {
        let (key, notes) = self.ticket.as_ref()?;
        let chosen = notes.no_entry;
        let buttons = no_entry_buttons(
            ["contracts-other-contract", "contracts-nothing-to-enter"],
            chosen,
            |reason| {
                cx.listener(move |this, _, _, cx| {
                    // Clicking the answer again takes it back.
                    this.set_no_entry((chosen != Some(reason)).then_some(reason), cx);
                })
            },
        );
        let done = chosen.map(|_| {
            div()
                .text_color(cx.theme().muted_foreground)
                .child("The ticket is done. Click again to take it back.")
        });
        // Without the workbook's rows nobody knows where the tickets are.
        let nowhere = TicketLinks::default();
        let book = self.entries.read(cx).list(cx).book();
        let links = book.map_or(&nowhere, EntryBook::links);
        let link = ticket_link("contracts-open-ticket", key, links);
        Some(
            h_flex()
                .gap_3()
                .child(h_flex().gap_1().child("Ticket").child(link))
                .child(buttons)
                .children(done),
        )
    }

    fn set_no_entry(&mut self, reason: Option<NoEntry>, cx: &mut Context<Self>) {
        let day = self.today.day;
        self.change_ticket(|notes| notes.set_no_entry(reason, day), cx);
    }

    /// Changes what is known about the ticket.
    pub(super) fn change_ticket(
        &mut self,
        change: impl FnOnce(&mut TicketNotes),
        cx: &mut Context<Self>,
    ) {
        let Some((key, notes)) = &mut self.ticket else {
            return;
        };
        let mut changed: TicketNotes = notes.clone();
        change(&mut changed);
        let saved = self
            .store
            .borrow_mut()
            .save_tickets([(key.as_str(), &changed)]);
        match saved {
            Ok(()) => {
                *notes = changed;
                self.error = None;
            }
            Err(error) => {
                error!(error = format!("{error:#}"), "the ticket was not saved");
                self.error = Some(format!("{error:#}").into());
            }
        }
        cx.notify();
    }
}
