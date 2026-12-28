//! The workbook's rows of tickets.

use rust_decimal::Decimal;

use crate::{
    check::{head_row, is_condition},
    error::CoreError,
    headers::Headers,
    layout::{Grid, Value, text},
};

/// A condition of the workbook that names a ticket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketRow {
    /// Its row in the conditions sheet.
    pub row: u32,
    /// The ticket's key.
    pub ticket: String,
    /// The condition's number.
    pub id: String,
    /// Its supplier.
    pub supplier: String,
    /// Its description.
    pub description: String,
    /// False for a draft.
    pub is_signed: bool,
    /// What it is expected to bring this year.
    pub value: Decimal,
    /// The code of the leading purchaser.
    pub purchaser: String,
}

/// Every condition with a ticket, from top to bottom.
pub fn read_ticket_rows(conditions: &impl Grid) -> Result<Vec<TicketRow>, CoreError> {
    let head = head_row(conditions)?;
    let headers = Headers::read(conditions, head);
    let ticket = headers.named("Link to CCH")?;
    let id = headers.named("Condition ID")?;
    let supplier = headers.named("Supplier (manual)")?;
    let description = headers.named("Description (on JV)")?;
    let signed = headers.named("JV SIGNED")?;
    let value = headers.named("estimation")?;
    let purchaser = headers.named("Leading Purchaser")?;
    let rows = (head + 1..=conditions.size().0).filter_map(|row| {
        let own = |column| text(conditions, row, column);
        let (key, number, name) = (own(ticket), own(id), own(supplier));
        (!key.is_empty() && is_condition(&number, &name)).then(|| TicketRow {
            row,
            ticket: key,
            id: number,
            supplier: name,
            description: own(description),
            is_signed: !own(signed).eq_ignore_ascii_case("no"),
            value: match conditions.content(row, value).value {
                Value::Number(number) => number,
                _ => Decimal::ZERO,
            },
            purchaser: own(purchaser),
        })
    });
    Ok(rows.collect())
}
