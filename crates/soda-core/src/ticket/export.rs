//! Reads the export of the ticket system.

use super::{ExportedTicket, ticket_number};
use crate::{
    error::CoreError,
    headers::Headers,
    layout::{Grid, HEADER_ROWS, text},
};

/// The row with the headers of tickets.
pub(super) fn ticket_head(grid: &impl Grid) -> Result<u32, CoreError> {
    let (last_row, last_column) = grid.size();
    let has = |row, name| (1..=last_column).any(|column| text(grid, row, column) == name);
    (1..=last_row.min(HEADER_ROWS))
        .find(|row| has(*row, "Key") && has(*row, "Status"))
        .ok_or(CoreError::MissingHeader("row with \"Key\" and \"Status\""))
}

/// The tickets of an export, in its order.
pub fn read_ticket_export(grid: &impl Grid) -> Result<Vec<ExportedTicket>, CoreError> {
    let head = ticket_head(grid)?;
    let headers = Headers::read(grid, head);
    let columns = [
        "Key",
        "Summary",
        "Issue Type",
        "Status",
        "Supplier (CCH)",
        "Post Process",
        "SODA",
    ];
    let mut found = [0; 7];
    for (column, name) in found.iter_mut().zip(columns) {
        *column = headers.named(name)?;
    }
    let tickets = (head + 1..=grid.size().0).filter_map(|row| {
        let [key, summary, kind, status, supplier, post_process, step] =
            found.map(|column| text(grid, row, column));
        ticket_number(&key)?;
        Some(ExportedTicket {
            key,
            summary,
            kind,
            status,
            supplier,
            post_process,
            step,
        })
    });
    Ok(tickets.collect())
}
