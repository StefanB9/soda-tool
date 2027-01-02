//! Reads the workbook, the export and the tracking file, and writes the sheet
//! for the colleagues.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use soda_core::{
    CONDITIONS, EntryBook, EntryCell, ExportedTicket, Grid, OVERVIEW_HEAD, Overview, Quarter,
    TicketLinks, TicketRow, Value, date, read_entry_book, read_overview, read_ticket_export,
    read_ticket_links, read_ticket_rows, read_workbook_year, tickets_of,
};
use soda_excel::{NewCell, NewSheet, Results, Workbook, new_workbook, save_new};

use crate::{
    entries::files::new_cell,
    outputs::files::free_name,
    sheet::{known_suppliers, sheet},
    years::read_years,
};

/// The sheet with the manual figures.
const FIGURES: &str = "Manual Entries";
/// How the names of the sheets with tickets start.
const OVERVIEW: &str = "OVERVIEW";
/// The sheet that names the purchasers.
const PURCHASERS: &str = "Purchaser Match";

/// What the workbook says.
#[derive(Debug, Clone)]
pub(crate) struct OpenedTickets {
    /// Its year; 0 if that cannot be read.
    pub(crate) year: u16,
    /// Its rows with tickets.
    pub(crate) rows: Vec<TicketRow>,
    /// Where the tickets are.
    pub(crate) links: TicketLinks,
    /// True if the estimates and purchasers are old.
    pub(crate) is_stale: bool,
    /// What new conditions need, or why they cannot be entered.
    pub(crate) entries: Result<EntryBook, String>,
}

/// The tracking file.
#[derive(Debug, Clone)]
pub(crate) struct Tracking {
    /// The quarters' sheets.
    pub(crate) overviews: Vec<Overview>,
    /// The purchasers' names by their codes.
    pub(crate) purchasers: BTreeMap<String, String>,
}

fn open(path: &Path) -> Result<Workbook> {
    let bytes = fs::read(path).context("cannot read the file")?;
    Workbook::open(bytes)
}

/// Opens the workbook.
pub(crate) fn open_tickets(path: &Path) -> Result<OpenedTickets> {
    let read = || -> Result<_> {
        let workbook = open(path)?;
        let conditions = sheet(&workbook, CONDITIONS)?;
        let entries = sheet(&workbook, FIGURES)
            .and_then(|figures| Ok(read_entry_book(&conditions, &figures)?));
        Ok(OpenedTickets {
            year: read_workbook_year(&conditions).unwrap_or_default(),
            rows: read_ticket_rows(&conditions)?,
            links: read_ticket_links(&conditions),
            is_stale: workbook.results()? == Results::Stale,
            entries: entries
                .map(|entries| entries.with_suppliers(known_suppliers(&workbook)))
                .map_err(|error: anyhow::Error| format!("{error:#}")),
        })
    };
    read().with_context(|| format!("cannot use {}", path.display()))
}

/// Opens one or two workbooks; the oldest comes first.
pub(crate) fn open_all_tickets(paths: &[PathBuf]) -> Result<Vec<OpenedTickets>> {
    let mut opened = read_years(paths, |path| open_tickets(path), |book| book.year)?;
    opened.sort_by_key(|book| book.year);
    Ok(opened)
}

/// Reads the export of the ticket system from its first sheet.
pub(crate) fn read_export(path: &Path) -> Result<Vec<ExportedTicket>> {
    let read = || -> Result<_> {
        let workbook = open(path)?;
        let name = workbook.sheet_names().next().context("it has no sheet")?;
        let tickets = read_ticket_export(&sheet(&workbook, name)?)?;
        ensure!(!tickets.is_empty(), "it has no tickets");
        Ok(tickets)
    };
    read().with_context(|| format!("{} is no export of tickets", path.display()))
}

/// Reads the sheets with tickets of a tracking file.
pub(crate) fn read_tracking(path: &Path) -> Result<Tracking> {
    let read = || -> Result<_> {
        let workbook = open(path)?;
        let names = workbook.sheet_names();
        let names = names.filter(|name| name.to_uppercase().starts_with(OVERVIEW));
        let overviews = names
            .map(|name| {
                let own = read_overview(name, &sheet(&workbook, name)?);
                own.with_context(|| format!("cannot use the sheet \"{name}\""))
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            !overviews.is_empty(),
            "it has no sheet whose name starts with \"{OVERVIEW}\""
        );
        let has_names = workbook.sheet_names().any(|name| name == PURCHASERS);
        let purchasers = if has_names {
            purchasers(&sheet(&workbook, PURCHASERS)?)
        } else {
            BTreeMap::new()
        };
        Ok(Tracking {
            overviews,
            purchasers,
        })
    };
    read().with_context(|| format!("{} is no tracking file", path.display()))
}

fn purchasers(grid: &impl Grid) -> BTreeMap<String, String> {
    let text = |row, column| match grid.content(row, column).value {
        Value::Text(text) => Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
        _ => None,
    };
    let rows = 1..=grid.size().0;
    rows.filter_map(|row| text(row, 1).zip(text(row, 2)))
        .collect()
}

/// A sheet for the colleagues.
#[derive(Debug, Clone)]
pub(crate) struct OverviewOrder {
    pub(crate) lines: Vec<Vec<EntryCell>>,
    pub(crate) checkers: [String; 2],
    pub(crate) quarter: Quarter,
    /// The day the export was read.
    pub(crate) exported: Option<u32>,
}

/// The row with the headers; the lines follow.
const HEAD: u32 = 4;

/// The rows above the lines, with the counters of the tracking file.
fn head(order: &OverviewOrder) -> Vec<Vec<NewCell>> {
    let last = HEAD + u32::try_from(order.lines.len()).unwrap_or_default().max(1);
    let first = HEAD + 1;
    let range = |column: char| format!("${column}${first}:${column}${last}");
    let relevant = range('K');
    let checked = |column| {
        let own = range(column);
        NewCell::Formula(format!("COUNTIFS({relevant},\"yes\",{own},\"<>\")"))
    };
    let ratio = |name: &str, count: &str| {
        let share = format!("IFERROR(ROUND({count}/K2*100,2),0)");
        NewCell::Formula(format!("\"{name}: \"&{share}&\" %\""))
    };
    let text = |text: &str| NewCell::Text(text.to_owned());
    let mut rows = vec![vec![NewCell::Empty; OVERVIEW_HEAD.len()]; 3];
    let exported = order.exported.and_then(date);
    let exported = exported.map_or_else(
        || "No export".to_owned(),
        |(year, month, day)| format!("Export {day:02}.{month:02}.{year:04}"),
    );
    let [first_name, second_name] = &order.checkers;
    for (row, column, cell) in [
        (0, 0, NewCell::Text(exported)),
        (0, 10, text("Comments / Check done")),
        (
            1,
            10,
            NewCell::Formula(format!("COUNTIF({relevant},\"yes\")")),
        ),
        (1, 12, ratio("Total Check Ratio", "(N2+P2)")),
        (1, 13, checked('N')),
        (1, 14, ratio("Check Ratio", "N2")),
        (1, 15, checked('P')),
        (1, 16, ratio("Check Ratio", "P2")),
        (2, 13, text(first_name)),
        (2, 15, text(second_name)),
    ] {
        let own = rows.get_mut(row).and_then(|row| row.get_mut(column));
        if let Some(own) = own {
            *own = cell;
        }
    }
    rows.push(OVERVIEW_HEAD.into_iter().map(text).collect());
    rows
}

/// "OVERVIEW 26-Q4".
fn sheet_name(quarter: Quarter) -> String {
    let (year, number) = (quarter.year() % 100, quarter.number());
    format!("{OVERVIEW} {year:02}-Q{number}")
}

/// The file's content, read again to be sure.
pub(crate) fn overview_bytes(order: &OverviewOrder) -> Result<Vec<u8>> {
    let mut rows = head(order);
    rows.extend(
        order
            .lines
            .iter()
            .map(|line| line.iter().map(new_cell).collect()),
    );
    let name = sheet_name(order.quarter);
    let bytes = new_workbook(&[NewSheet {
        name: &name,
        head: HEAD,
        rows: &rows,
    }])?;
    let written = Workbook::open(bytes.clone()).context("the new file cannot be read again")?;
    let read = read_overview(&name, &sheet(&written, &name)?)?;
    ensure!(
        tickets_of(&[read]).len() == order.lines.len(),
        "the new file does not hold every ticket; nothing was written"
    );
    Ok(bytes)
}

/// Writes the file into a folder; a name that is taken gets a number.
pub(crate) fn write_overview(
    quarter: Quarter,
    day: u32,
    bytes: &[u8],
    folder: &Path,
) -> Result<PathBuf> {
    let (year, month, day) = date(day).context("today is not known")?;
    let number = quarter.number();
    let stem = format!(
        "Tickets_{}-Q{number}_{year:04}-{month:02}-{day:02}",
        quarter.year()
    );
    let path = free_name(folder, &stem, "xlsx");
    save_new(&path, bytes)?;
    Ok(path)
}
