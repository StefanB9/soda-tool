//! The sheet in which the colleagues check.

use rust_decimal::Decimal;

use super::{ExportedTicket, TicketLinks, TicketNotes, TicketRow};
use crate::entry::EntryCell;

/// The headers of the sheet.
pub const OVERVIEW_HEAD: [&str; 20] = [
    "Key",
    "Summary",
    "Issue Type",
    "Status",
    "Supplier (CCH)",
    "Post Process",
    "SODA",
    "Purchaser",
    "Value",
    "signed?",
    "SODA/MR relevant",
    "Date",
    "Comment",
    "Date Checked",
    "Comment/Finding",
    "Date Checked",
    "Comment/Finding",
    "Date",
    "Response",
    "TO DO",
];

/// A ticket for the sheet.
#[derive(Debug, Clone)]
pub struct OverviewTicket<'a> {
    /// What the ticket system says.
    pub ticket: &'a ExportedTicket,
    /// What was entered by hand.
    pub notes: &'a TicketNotes,
    /// Its rows in the newest workbook that has some; they have the value.
    pub rows: &'a [TicketRow],
    /// Whether all its rows are signed, whatever the year.
    pub is_signed: bool,
    /// The name of the leading purchaser.
    pub purchaser: &'a str,
    /// The next step in words.
    pub step: &'a str,
}

fn text(text: &str) -> EntryCell {
    if text.is_empty() {
        EntryCell::Empty
    } else {
        EntryCell::Text(text.to_owned())
    }
}

fn day(day: Option<u32>) -> EntryCell {
    day.map_or(EntryCell::Empty, EntryCell::Day)
}

fn yes_or_no(answer: Option<bool>) -> EntryCell {
    match answer {
        Some(true) => text("yes"),
        Some(false) => text("no"),
        None => EntryCell::Empty,
    }
}

/// The sheet's lines, each in the columns of [`OVERVIEW_HEAD`], with links to
/// the tickets.
pub fn overview_rows(tickets: &[OverviewTicket<'_>], links: &TicketLinks) -> Vec<Vec<EntryCell>> {
    let rows = tickets.iter().map(|one| {
        let (ticket, notes, rows) = (one.ticket, one.notes, one.rows);
        let has_rows = !rows.is_empty();
        let signed = has_rows.then_some(one.is_signed);
        // The checks are counted among the relevant ones.
        let relevant = notes.relevant.or(has_rows.then_some(true));
        let value: Decimal = rows.iter().map(|row| row.value).sum();
        let [first, second] = notes.checks.each_ref().map(|check| {
            check
                .as_ref()
                .map_or([EntryCell::Empty, EntryCell::Empty], |own| {
                    [day(own.day), text(&own.finding)]
                })
        });
        let [first_day, first_finding] = first;
        let [second_day, second_finding] = second;
        vec![
            text(&ticket.key).linked(links),
            text(&ticket.summary),
            text(&ticket.kind),
            text(&ticket.status),
            text(&ticket.supplier),
            text(&ticket.post_process),
            text(&ticket.step),
            text(one.purchaser),
            if has_rows {
                EntryCell::Number(value.round_dp(2))
            } else {
                EntryCell::Empty
            },
            yes_or_no(signed),
            yes_or_no(relevant),
            day(notes.entered),
            text(&notes.comment_with_reason()),
            first_day,
            first_finding,
            second_day,
            second_finding,
            day(notes.responded),
            text(&notes.response),
            text(one.step),
        ]
    });
    rows.collect()
}
