//! For which years a ticket is.

use gpui_kit::{
    App, Context, Div, InteractiveElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{ActiveTheme, Selectable, Sizable, button::Button, h_flex, v_flex},
    div,
};
use soda_core::{Finished, Todo};

use super::TicketsPage;
use crate::{
    entries::EntryList,
    tickets::Ticket,
    years::{year_answers, year_button},
};

/// The years of the opened workbooks in which a ticket has rows or needs them.
fn needed(ticket: &Ticket<'_>, entries: &[EntryList]) -> Vec<u16> {
    let years = entries.iter().map(EntryList::year);
    let is_needed = |year: &u16| {
        let own = ticket.notes.years.get(year);
        own.is_some_and(|own| own.is_needed)
            || ticket.rows.iter().any(|(own, _)| own == year)
            || ticket.steps.iter().any(|step| step.year == Some(*year))
    };
    years.filter(is_needed).collect()
}

impl TicketsPage {
    /// The list for a new row of a ticket; `None` if its year is not known.
    pub(super) fn place_to_enter(ticket: &Ticket<'_>, entries: &[EntryList]) -> Option<usize> {
        if entries.len() < 2 {
            return Some(0);
        }
        let place = |year: u16| entries.iter().position(|list| list.year() == year);
        // The step that matters most comes first.
        let step = ticket.steps.first().and_then(|step| place(step.year?));
        step.or_else(|| needed(ticket, entries).last().and_then(|year| place(*year)))
    }

    fn years(&self, cx: &App) -> Option<[u16; 2]> {
        let years = self
            .entries
            .iter()
            .map(|view| view.read(cx).list(cx).year());
        years.collect::<Vec<_>>().try_into().ok()
    }

    /// The buttons for the new rows of each year.
    pub(super) fn year_switch(&self, cx: &Context<Self>) -> Option<Div> {
        let buttons = self.years(cx)?.into_iter().enumerate();
        let buttons = buttons.map(|(place, year)| {
            year_button("tickets-year", year, place == self.current).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.current = place;
                    cx.notify();
                },
            ))
        });
        Some(h_flex().gap_1().children(buttons))
    }

    /// Asks for which years a ticket is, if two workbooks are open.
    pub(super) fn years_part(
        &self,
        ticket: &Ticket<'_>,
        entries: &[EntryList],
        cx: &Context<Self>,
    ) -> Option<Div> {
        let years = self.years(cx)?;
        let is_over = matches!(
            ticket.todo,
            Todo::HasRows | Todo::Done(Finished::NoEntry(_) | Finished::Cancelled)
        );
        if is_over {
            return None;
        }
        let needed = needed(ticket, entries);
        let answers = year_answers(years).into_iter().enumerate();
        let answers = answers.map(|(index, (name, own))| {
            Button::new(("tickets-for", index))
                .small()
                .label(name)
                .selected(own == needed)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change(|notes| notes.set_needed(&years, &own), window, cx);
                }))
        });
        let ask = needed.is_empty().then(|| {
            div()
                .id("tickets-for-note")
                .test_support()
                .text_color(cx.theme().muted_foreground)
                .child("Choose the year, or enter it from its contract, which usually says it.")
        });
        Some(
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .gap_3()
                        .child("The ticket is for")
                        .child(h_flex().gap_1().children(answers)),
                )
                .children(ask),
        )
    }
}
