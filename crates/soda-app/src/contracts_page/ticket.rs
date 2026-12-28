//! The ticket that the contracts belong to.

use anyhow::Result;
use gpui_kit::{
    Context, Div, ParentElement, Styled,
    component::{ActiveTheme, h_flex},
    div,
};
use soda_core::{NoEntry, TicketNotes};
use tracing::error;

use super::ContractsPage;
use crate::no_entry::no_entry_buttons;

impl ContractsPage {
    /// New rows get this ticket.
    pub(crate) fn set_ticket(&mut self, ticket: Option<String>) -> Result<()> {
        self.ticket = match ticket {
            Some(key) => {
                let notes = self.store.borrow().tickets()?.tickets.remove(&key);
                Some((key, notes.unwrap_or_default()))
            }
            None => None,
        };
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
        Some(
            h_flex()
                .gap_3()
                .child(format!("Ticket {key}"))
                .child(buttons)
                .children(done),
        )
    }

    fn set_no_entry(&mut self, reason: Option<NoEntry>, cx: &mut Context<Self>) {
        let Some((key, notes)) = &mut self.ticket else {
            return;
        };
        let mut changed: TicketNotes = notes.clone();
        changed.set_no_entry(reason, self.today.day);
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
