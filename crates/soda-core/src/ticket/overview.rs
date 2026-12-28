//! Reads the sheets in which tickets are tracked and checked.

use std::collections::BTreeMap;

use rust_decimal::prelude::ToPrimitive;

use super::{TicketCheck, TicketNotes, export::ticket_head, ticket_number};
use crate::{
    calendar::day as day_of,
    error::CoreError,
    headers::Headers,
    layout::{Grid, Value, text},
};

/// Days from the first day of Excel's calendar to 1970-01-01.
const EXCEL_TO_1970: u32 = 25_569;

/// A quarter's sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overview {
    /// Its name, which ends with the quarter.
    pub name: String,
    /// Who checks.
    pub checkers: [String; 2],
    lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    row: u32,
    key: String,
    notes: TicketNotes,
    /// What was typed there.
    typed: Vec<String>,
}

impl Line {
    fn is_filled(&self) -> bool {
        self.typed.iter().any(|text| !text.is_empty())
    }
}

/// A day of the calendar in a cell, counted from 1970-01-01. Some dates are
/// texts such as "9/30/2026".
fn day(grid: &impl Grid, row: u32, column: u32) -> Option<u32> {
    match grid.content(row, column).value {
        Value::Number(number) => number.trunc().to_u32()?.checked_sub(EXCEL_TO_1970),
        Value::Text(text) => {
            let is_american = text.contains('/');
            let parts: Option<Vec<u16>> = text
                .trim()
                .split(['/', '.'])
                .map(|part| part.parse().ok())
                .collect();
            let [first, second, year] = *parts?.as_slice() else {
                return None;
            };
            let (month, day) = if is_american {
                (first, second)
            } else {
                (second, first)
            };
            day_of(year, u8::try_from(month).ok()?, u8::try_from(day).ok()?)
        }
        _ => None,
    }
}

/// Reads a quarter's sheet.
pub fn read_overview(name: &str, grid: &impl Grid) -> Result<Overview, CoreError> {
    let head = ticket_head(grid)?;
    let headers = Headers::read(grid, head);
    let (last_row, last_column) = grid.size();
    let key = headers.named("Key")?;
    let relevant = headers.named("SODA/MR relevant")?;
    let comment = headers.named("Comment")?;
    let response = headers.named("Response")?;
    let columns = |is_own: fn(&str) -> bool| {
        (1..=last_column).filter(move |column| is_own(&text(grid, head, *column)))
    };
    let mut dates = columns(|name| name == "Date");
    let (Some(entered), Some(responded)) = (dates.next(), dates.next()) else {
        return Err(CoreError::NoColumn("Date".to_owned()));
    };
    let mut checked = columns(|name| name.starts_with("Date Checked"));
    let (Some(first), Some(second)) = (checked.next(), checked.next()) else {
        return Err(CoreError::NoColumn("Date Checked".to_owned()));
    };
    let checks = [first, second];
    let signed = headers.find("signed?").unwrap_or(relevant);
    let lines = (head + 1..=last_row).filter_map(|row| {
        let own = |column| text(grid, row, column);
        let key = own(key);
        ticket_number(&key)?;
        // The finding stands next to its date.
        let checks = checks.map(|column| {
            let (date, finding) = (own(column), own(column + 1));
            let is_checked = !date.is_empty() || !finding.is_empty();
            let day = day(grid, row, column);
            // The user sees what cannot be read as a date.
            let finding = if day.is_none() {
                format!("{date} {finding}").trim().to_owned()
            } else {
                finding
            };
            is_checked.then_some(TicketCheck { day, finding })
        });
        Some(Line {
            row,
            key,
            notes: TicketNotes {
                relevant: match own(relevant).to_lowercase().as_str() {
                    "yes" => Some(true),
                    "no" => Some(false),
                    _ => None,
                },
                entered: day(grid, row, entered),
                comment: own(comment),
                checks,
                response: own(response),
                responded: day(grid, row, responded),
                ..TicketNotes::default()
            },
            typed: (signed..=response).map(own).collect(),
        })
    });
    let above = head.saturating_sub(1);
    Ok(Overview {
        name: name.to_owned(),
        checkers: checks.map(|column| text(grid, above, column)),
        lines: lines.collect(),
    })
}

/// What the sheets say about each ticket: the newest entries count. The flag
/// tells whether the ticket is in the newest sheet.
///
/// A new quarter starts as a copy of the sheet before with other tickets, so a
/// line that says the same in both sheets was not cleared.
pub fn tickets_of(overviews: &[Overview]) -> BTreeMap<String, (TicketNotes, bool)> {
    let mut sheets: Vec<&Overview> = overviews.iter().collect();
    sheets.sort_by(|a, b| b.name.cmp(&a.name));
    let mut tickets: BTreeMap<String, (TicketNotes, bool)> = BTreeMap::new();
    for (place, sheet) in sheets.iter().enumerate() {
        let before = sheets.get(place + 1).into_iter();
        let before = before.flat_map(|before| &before.lines);
        let before: BTreeMap<u32, &Line> = before.map(|line| (line.row, line)).collect();
        for line in &sheet.lines {
            let is_left = before
                .get(&line.row)
                .is_some_and(|before| before.typed == line.typed);
            let is_filled = line.is_filled() && !is_left;
            if !is_filled && place > 0 {
                continue;
            }
            let notes = if is_filled {
                line.notes.clone()
            } else {
                TicketNotes::default()
            };
            let known = tickets
                .entry(line.key.clone())
                .or_insert_with(|| (notes.clone(), place == 0));
            if known.0 == TicketNotes::default() {
                known.0 = notes;
            }
        }
    }
    tickets
}

/// What the app takes over from the tracking file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TakenOver {
    /// The tickets that are not finished.
    pub tickets: BTreeMap<String, TicketNotes>,
    /// The highest ticket number; later tickets are new.
    pub last: Option<u32>,
}

/// Takes over the tickets of the newest sheet, and those of earlier ones that
/// were entered but not checked.
pub fn take_over(overviews: &[Overview]) -> TakenOver {
    let lines = overviews.iter().flat_map(|sheet| &sheet.lines);
    let last = lines.filter_map(|line| ticket_number(&line.key)).max();
    let tickets = tickets_of(overviews).into_iter();
    let tickets = tickets.filter(|(_, (notes, is_newest))| {
        *is_newest || (notes.relevant == Some(true) && !notes.is_checked())
    });
    TakenOver {
        tickets: tickets.map(|(key, (notes, _))| (key, notes)).collect(),
        last,
    }
}
