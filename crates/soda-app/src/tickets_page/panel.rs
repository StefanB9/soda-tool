//! What is known about the selected ticket and the next step.

use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::Input,
        v_flex,
    },
    div,
};
use soda_core::{Finished, TicketCheck, Todo};

use super::{TicketsPage, table::value};
use crate::{
    entries::EntryList,
    no_entry::no_entry_buttons,
    panel::line,
    text,
    ticket_link::ticket_link,
    tickets::{Ticket, open_drafts, steps_text},
};

/// How many differing checks are shown at once.
const SHOWN: usize = 4;

/// What the next step means.
fn explanation(todo: Todo) -> &'static str {
    match todo {
        Todo::TooEarly => "The contract can still change. Nothing has to be entered yet.",
        Todo::EnterDraft => "The contract is approved, but not signed: enter it as a draft.",
        Todo::EnterSigned => "The contract is signed, and the workbook has no row for it.",
        Todo::NowSigned => "The contract is signed, but the workbook still has a draft.",
        Todo::SignedOrCancelled => {
            "The export does not say how it was closed, and the workbook has no signed row."
        }
        Todo::DeleteDrafts => "It was cancelled, but the workbook still has a draft.",
        Todo::Transfer => {
            "It is entered here. Write the file under \"New rows\" and follow its steps; then open \
             the new copy of the workbook."
        }
        Todo::AwaitSignature => "Its draft is in the workbook.",
        Todo::Check => "Its rows are in the workbook. A colleague has to check them.",
        Todo::Answer => "A colleague found something. Correct it, then answer.",
        Todo::HasRows => {
            "You said that there is nothing to enter, but it has rows in the workbook or under \
             \"New rows\". Take that back or delete the rows."
        }
        Todo::OpenWorkbook => {
            "The app knows from before that the year has rows. Choose its workbook on the first \
             page too."
        }
        Todo::Done(Finished::NoEntry(_)) => "It has nothing for the workbook.",
        Todo::Done(Finished::Cancelled) => "It was cancelled, and no draft is left.",
        Todo::Done(Finished::Checked) => "Its rows were checked.",
    }
}

/// A check in one line.
fn check_text(check: &TicketCheck) -> String {
    let day = check.day.map(text::day);
    let finding = Some(check.finding.clone()).filter(|finding| !finding.is_empty());
    let parts: Vec<String> = day.into_iter().chain(finding).collect();
    parts.join(": ")
}

impl TicketsPage {
    pub(super) fn panel(&self, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let entries = self.entry_lists(cx);
        let list = self.list(cx);
        let ticket = self.selected.as_ref();
        let Some(ticket) = ticket.and_then(|key| list.ticket(key, &entries)) else {
            return div()
                .p_4()
                .text_color(muted)
                .child("Select a ticket to see what has to be done.");
        };
        let exported = ticket.exported;
        let summary = exported.map_or_else(
            || "It is not in the export".to_owned(),
            |own| own.summary.clone(),
        );
        let border = cx.theme().border;
        let own = || v_flex().gap_2().pt_3().border_t_1().border_color(border);
        v_flex()
            .p_4()
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .child(h_flex().text_base().child(ticket_link(
                        "tickets-open-shown",
                        ticket.key,
                        list.links(),
                    )))
                    .child(summary),
            )
            .child(
                v_flex()
                    .id("tickets-step")
                    .test_support()
                    .gap_1()
                    .child(div().text_base().child(steps_text(&ticket.steps)))
                    .child(div().text_color(muted).child(explanation(ticket.todo))),
            )
            .children(self.years_part(&ticket, &entries, cx))
            .child(self.steps(&ticket, &entries, cx))
            .child(
                own().child(
                    div()
                        .id("tickets-comment")
                        .test_support()
                        .child(Input::new(&self.comment)),
                ),
            )
            .children(self.checks(&ticket, cx).map(|checks| own().child(checks)))
            .child(own().child(self.facts(&ticket, cx)))
            .children((!ticket.rows.is_empty()).then(|| own().child(Self::rows(&ticket, cx))))
    }

    /// The buttons for the next step.
    fn steps(&self, ticket: &Ticket<'_>, entries: &[EntryList], cx: &Context<Self>) -> Div {
        let enter = |is_first: bool| {
            let mut contract = Button::new("tickets-contract").label("Enter from its contract…");
            let mut row = Button::new("tickets-enter").label("Empty row");
            if is_first {
                contract = contract.primary();
            } else {
                row = row.label("Another empty row");
            }
            // An empty row does not say for which year it is.
            let has_place = Self::place_to_enter(ticket, entries).is_some();
            let row = has_place
                .then(|| row.on_click(cx.listener(|this, _, window, cx| this.enter(window, cx))));
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(contract.on_click(cx.listener(|this, _, _, cx| this.enter_contract(cx))))
                .children(row)
        };
        let decide = || {
            h_flex()
                .gap_2()
                .child(
                    Button::new("tickets-signed")
                        .label("It was signed")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.change(|notes| notes.cancelled = Some(false), window, cx);
                        })),
                )
                .child(
                    Button::new("tickets-cancelled")
                        .label("It was cancelled")
                        .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
                )
        };
        // What was said about a closed ticket can be wrong.
        let again = ticket.notes.cancelled.map(|cancelled| {
            let said = if cancelled { "cancelled" } else { "signed" };
            h_flex().child(
                Button::new("tickets-again")
                    .ghost()
                    .small()
                    .label(format!("Take back that it was {said}"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.change(|notes| notes.cancelled = None, window, cx);
                    })),
            )
        });
        let steps = match ticket.todo {
            Todo::EnterDraft | Todo::EnterSigned => v_flex()
                .gap_2()
                .child(enter(true))
                .child(self.no_entry(ticket, cx)),
            Todo::NowSigned => Self::draft_buttons(ticket, entries, cx),
            Todo::SignedOrCancelled => v_flex()
                .gap_2()
                .child(decide())
                .child(self.no_entry(ticket, cx)),
            Todo::DeleteDrafts => h_flex().child(
                Button::new("tickets-delete")
                    .primary()
                    .label("List the draft for deletion")
                    .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
            ),
            Todo::Transfer => v_flex()
                .gap_2()
                .child(
                    h_flex().child(
                        Button::new("tickets-transfer")
                            .primary()
                            .label("Show the new rows")
                            .on_click(cx.listener(|this, _, _, cx| this.show_entries(cx))),
                    ),
                )
                .child(enter(false)),
            Todo::Answer => self.answers(cx),
            Todo::AwaitSignature | Todo::Check => enter(false),
            Todo::TooEarly | Todo::OpenWorkbook => self.no_entry(ticket, cx),
            Todo::HasRows => self.take_back(cx),
            Todo::Done(Finished::NoEntry(_)) => v_flex()
                .gap_2()
                .child(self.no_entry(ticket, cx))
                .child(self.take_back(cx)),
            Todo::Done(_) => div(),
        };
        v_flex().gap_2().child(steps).children(again)
    }

    /// Leads to the drafts that are signed now.
    fn draft_buttons(ticket: &Ticket<'_>, entries: &[EntryList], cx: &Context<Self>) -> Div {
        let drafts = open_drafts(ticket, entries).into_iter().enumerate();
        let drafts = drafts.map(|(place, (year, row))| {
            let id = row.id.clone();
            let of_year = if entries.len() > 1 {
                format!(" · {year}")
            } else {
                String::new()
            };
            h_flex().child(
                Button::new(("tickets-draft", place))
                    .primary()
                    .label(format!("Open {} · {}{of_year}", row.id, row.description))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_draft(year, &id, window, cx);
                    })),
            )
        });
        v_flex().gap_2().children(drafts)
    }

    fn answers(&self, cx: &Context<Self>) -> Div {
        let is_empty = self.response.read(cx).value().trim().is_empty();
        v_flex()
            .gap_2()
            .child(
                div()
                    .id("tickets-response")
                    .test_support()
                    .child(Input::new(&self.response)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("tickets-answer")
                            .primary()
                            .label("Answer")
                            .disabled(is_empty)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let response = this.response.read(cx).value().to_string();
                                this.answer(&response, window, cx);
                            })),
                    )
                    .child(
                        Button::new("tickets-no-change")
                            .label("Nothing to change")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.answer("No change needed", window, cx);
                            })),
                    ),
            )
    }

    /// Why there is nothing to enter.
    fn no_entry(&self, ticket: &Ticket<'_>, cx: &Context<Self>) -> Div {
        let day = self.today.day;
        no_entry_buttons(
            ["tickets-other-contract", "tickets-nothing"],
            ticket.notes.no_entry,
            |reason| {
                cx.listener(move |this, _, window, cx| {
                    this.change(|notes| notes.set_no_entry(Some(reason), day), window, cx);
                })
            },
        )
    }

    fn take_back(&self, cx: &Context<Self>) -> Div {
        let day = self.today.day;
        h_flex().child(
            Button::new("tickets-take-back")
                .label("There is something to enter")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change(|notes| notes.set_no_entry(None, day), window, cx);
                })),
        )
    }

    /// What the colleagues said and what was answered.
    fn checks(&self, ticket: &Ticket<'_>, cx: &Context<Self>) -> Option<Div> {
        let notes = ticket.notes;
        if !notes.is_checked() {
            return None;
        }
        let warning = cx.theme().warning;
        let list = self.list(cx);
        let checks = notes
            .checks
            .iter()
            .enumerate()
            .filter_map(|(place, check)| {
                let check = check.as_ref()?;
                let own = line(list.checker(place), check_text(check));
                Some(if check.has_finding() {
                    own.text_color(warning)
                } else {
                    own
                })
            });
        let response = (!notes.response.is_empty()).then(|| {
            let day = notes.responded.map(text::day);
            let name = day.map_or_else(|| "Answer".to_owned(), |day| format!("Answer, {day}"));
            line(name, notes.response.clone())
        });
        Some(v_flex().gap_1().children(checks).children(response))
    }

    fn facts(&self, ticket: &Ticket<'_>, cx: &Context<Self>) -> Div {
        let exported = ticket.exported.into_iter().flat_map(|own| {
            [
                ("Status", &own.status),
                ("Supplier", &own.supplier),
                ("Kind", &own.kind),
                ("Post process", &own.post_process),
                ("Entry step", &own.step),
            ]
        });
        let exported = exported
            .filter(|(_, text)| !text.is_empty() && *text != "0")
            .map(|(name, text)| line(name, text.clone()));
        let is_decided = ticket.notes.no_entry.is_some();
        let entered = ticket.notes.entered.map(|day| {
            line(
                if is_decided { "Decided" } else { "Entered" },
                text::day(day),
            )
        });
        let purchaser = self.list(cx).purchaser(ticket);
        let purchaser = (!purchaser.is_empty()).then(|| line("Purchaser", purchaser));
        v_flex()
            .gap_1()
            .children(exported)
            .children(purchaser)
            .children(entered)
    }

    /// The ticket's rows in the workbook.
    fn rows(ticket: &Ticket<'_>, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let years = ticket.rows.iter().map(|(year, rows)| {
            let lines = rows.iter().map(|row| {
                let state = if row.is_signed { "signed" } else { "draft" };
                line(
                    format!("Row {}, {state}", row.row),
                    format!("{} · {}", row.id, row.description),
                )
            });
            let title = format!("In the workbook of {year}");
            v_flex()
                .gap_1()
                .child(div().text_color(muted).child(title))
                .children(lines)
                .child(line(format!("Value {year}"), value(rows)))
        });
        v_flex().gap_3().children(years)
    }

    /// The checks of a file that differ from those known.
    pub(super) fn conflicts(&self, cx: &Context<Self>) -> Option<Div> {
        let list = self.list(cx);
        let all = list.conflicts();
        if all.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let lines = all.iter().take(SHOWN).enumerate().map(|(index, one)| {
            let known = list.saved().tickets.get(&one.key);
            let known = known.and_then(|notes| notes.checks.get(one.place)?.as_ref());
            let known = known.map_or_else(String::new, check_text);
            let (file, own) = (one.clone(), one.clone());
            h_flex()
                .gap_2()
                .child(ticket_link(
                    ("tickets-open-conflict", index),
                    &one.key,
                    list.links(),
                ))
                .child(div().flex_1().min_w_0().child(format!(
                    "{}: here \"{known}\", in the file \"{}\"",
                    list.checker(one.place),
                    check_text(&one.read)
                )))
                .child(
                    Button::new(("tickets-take-file", index))
                        .small()
                        .label("Take the file's")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.settle(&file, true, cx);
                        })),
                )
                .child(
                    Button::new(("tickets-keep-own", index))
                        .small()
                        .label("Keep this one")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.settle(&own, false, cx);
                        })),
                )
        });
        let more = all.len().saturating_sub(SHOWN);
        let more = (more > 0).then(|| {
            div()
                .text_color(theme.muted_foreground)
                .child(format!("{more} more after these"))
        });
        Some(
            v_flex()
                .gap_2()
                .p_3()
                .border_1()
                .border_color(theme.warning)
                .rounded(theme.radius)
                .children(lines)
                .children(more),
        )
    }
}
