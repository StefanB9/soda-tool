//! Reads the figures of both sides.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;

use super::{Data, Entries, Entry};
use crate::{
    calendar::MONTHS,
    error::CoreError,
    layout::{Grid, HEADER_ROWS, Value, text},
    quarter::Quarter,
    rates,
};

const SUPPLIER: &str = "Supplier (manual)";
const CONTRACTOR: &str = "Contractor";
const ORGANISATION: &str = "Pur. Org.";
const COMPANY: &str = "Company code";
const COMPANY_NAME: &str = "company Code Name";
const VENDOR: &str = "Vendor";
const CURRENCY: &str = "Document foreign currency";
const YEAR: &str = "Calendar year";
const NET_SALES: &str = "Sum of Net Sales";
/// Accounts have six digits; other numbers above a table are periods.
const FIRST_ACCOUNT: u32 = 100_000;

/// The figures of the workbook and of the source.
pub(super) fn both<G: Grid>(
    data: Data,
    workbook: &G,
    source: &G,
    quarter: Quarter,
) -> Result<(Entries, Entries), CoreError> {
    let year = quarter.year();
    match data {
        Data::Volumes | Data::Estimates => {
            let mut columns = volume_columns(data, year);
            keep_present(workbook, &mut columns)?;
            Ok((
                volumes(workbook, "Sum of ", &columns)?,
                volumes(source, "", &columns)?,
            ))
        }
        Data::Currency => Ok((currency_here(workbook)?, currency_there(source, year)?)),
        Data::Rates => {
            let here = rates_here(workbook, year)?;
            let there = rates_there(source, year, &here)?;
            Ok((here, there))
        }
        Data::Split | Data::SplitYear => {
            let table = ShareTable::find(workbook)?;
            let there = bookings(source, &table, quarter, data == Data::SplitYear)?;
            Ok((table.entries(workbook), there))
        }
        Data::Talks => talks(workbook, source, year),
        Data::Growth => Ok((growth(workbook)?, growth(source)?)),
        Data::Weights => Ok((weights_here(workbook, year)?, weights_there(source, year)?)),
    }
}

/// The first row with all these headers, and their columns.
fn columns<const N: usize>(
    grid: &impl Grid,
    names: [&str; N],
) -> Result<(u32, [u32; N]), CoreError> {
    let (last_row, last_column) = grid.size();
    let mut missing = names.first().copied().unwrap_or_default();
    // The row with most of the headers says best what is missing.
    let mut most = 0;
    for row in 1..=last_row.min(HEADER_ROWS) {
        let headers: Vec<String> = (1..=last_column)
            .map(|column| text(grid, row, column))
            .collect();
        let found = names.map(|name| {
            (1..)
                .zip(&headers)
                .find(|(_, header)| header.eq_ignore_ascii_case(name))
                .map(|(column, _)| column)
        });
        let count = found.iter().flatten().count();
        if count == N {
            return Ok((row, found.map(Option::unwrap_or_default)));
        }
        if count > most {
            most = count;
            let lost = names
                .iter()
                .zip(&found)
                .find(|(_, column)| column.is_none());
            missing = lost.map_or(missing, |(name, _)| *name);
        }
    }
    Err(CoreError::NoColumn(missing.to_owned()))
}

/// The columns to compare, with their month.
fn volume_columns(data: Data, year: u16) -> Vec<(String, Option<u8>)> {
    if data == Data::Estimates {
        return vec![(format!("PV {year} YE (est.)"), None)];
    }
    (1..)
        .zip(MONTHS)
        .map(|(month, name)| {
            let short = name.get(..3).unwrap_or(name);
            (format!("PV {short} {:02}", year % 100), Some(month))
        })
        .collect()
}

/// Leaves out the columns the workbook doesn't have, such as later months.
fn keep_present(grid: &impl Grid, wanted: &mut Vec<(String, Option<u8>)>) -> Result<(), CoreError> {
    let (head, _) = columns(grid, [SUPPLIER, CONTRACTOR])?;
    let headers: BTreeSet<String> = (1..=grid.size().1)
        .map(|column| text(grid, head, column).to_lowercase())
        .collect();
    let first = wanted.first().map(|(name, _)| name.clone());
    wanted.retain(|(name, _)| headers.contains(&format!("sum of {}", name.to_lowercase())));
    match first {
        Some(first) if wanted.is_empty() => Err(CoreError::NoColumn(format!("Sum of {first}"))),
        _ => Ok(()),
    }
}

fn volumes(
    grid: &impl Grid,
    prefix: &str,
    wanted: &[(String, Option<u8>)],
) -> Result<Entries, CoreError> {
    let (head, [supplier, contractor]) = columns(grid, [SUPPLIER, CONTRACTOR])?;
    let (last_row, last_column) = grid.size();
    let mut found = Vec::with_capacity(wanted.len());
    for (name, month) in wanted {
        let header = format!("{prefix}{name}");
        let column = (1..=last_column)
            .find(|&column| text(grid, head, column).eq_ignore_ascii_case(&header))
            .ok_or(CoreError::NoColumn(header))?;
        found.push((column, name, *month));
    }
    let mut entries = Entries::default();
    for row in head + 1..=last_row {
        let (supplier, contractor) = (text(grid, row, supplier), text(grid, row, contractor));
        // Totals have no contractor.
        if supplier.is_empty() || contractor.is_empty() {
            continue;
        }
        for &(column, name, month) in &found {
            entries.add(Entry {
                about: format!("{supplier}-{contractor}, {name}"),
                month,
                value: grid.content(row, column).value,
                cell: (row, column),
            });
        }
    }
    Ok(entries)
}

fn month(text: &str) -> Option<u8> {
    text.parse().ok().filter(|month| (1..=12).contains(month))
}

fn currency_here(grid: &impl Grid) -> Result<Entries, CoreError> {
    let (head, [company, vendor, currency]) = columns(grid, [COMPANY, VENDOR, CURRENCY])?;
    let (last_row, last_column) = grid.size();
    let months: Vec<(u32, u8)> = (currency + 1..=last_column)
        .map(|column| (column, text(grid, head, column)))
        // Sums per quarter follow the months.
        .take_while(|(_, header)| header.is_empty() || month(header).is_some())
        .filter_map(|(column, header)| Some((column, month(&header)?)))
        .collect();
    let mut entries = Entries::default();
    for row in head + 1..=last_row {
        let names = [company, vendor, currency].map(|column| text(grid, row, column));
        if names.iter().any(String::is_empty) {
            continue;
        }
        for &(column, month) in &months {
            entries.add(Entry {
                about: format!("{}, month {month}", names.join(", ")),
                month: Some(month),
                value: grid.content(row, column).value,
                cell: (row, column),
            });
        }
    }
    Ok(entries)
}

fn currency_there(grid: &impl Grid, year: u16) -> Result<Entries, CoreError> {
    let (head, [years, period, company, vendor, currency, amount]) = columns(
        grid,
        [
            YEAR,
            "Posting period",
            COMPANY,
            VENDOR,
            CURRENCY,
            "PV doc curr.",
        ],
    )?;
    let year = year.to_string();
    let mut entries = Entries::default();
    for row in head + 1..=grid.size().0 {
        if text(grid, row, years) != year {
            continue;
        }
        let Some(month) = month(&text(grid, row, period)) else {
            continue;
        };
        let names = [company, vendor, currency].map(|column| text(grid, row, column));
        entries.add(Entry {
            about: format!("{}, month {month}", names.join(", ")),
            month: Some(month),
            value: grid.content(row, amount).value,
            cell: (row, amount),
        });
    }
    Ok(entries)
}

fn rate(currency: &str, month: u8, value: Value, cell: (u32, u32)) -> Entry {
    Entry {
        about: format!("{currency}, month {month}"),
        month: Some(month),
        value,
        cell,
    }
}

fn rates_here(grid: &impl Grid, year: u16) -> Result<Entries, CoreError> {
    let mut entries = Entries::default();
    for (currency, (_, month), cell) in rates::cells(grid)?
        .into_iter()
        .filter(|(_, (of, _), _)| *of == year)
    {
        let value = grid.content(cell.0, cell.1).value;
        entries.add(rate(&currency, month, value, cell));
    }
    Ok(entries)
}

/// The rates that the workbook has, too: its source knows more currencies.
fn rates_there(grid: &impl Grid, year: u16, here: &Entries) -> Result<Entries, CoreError> {
    let (head, [months]) = columns(grid, ["Month"])?;
    let (last_row, last_column) = grid.size();
    let mut entries = Entries::default();
    for row in head + 1..=last_row {
        let Some((of, month)) = rates::first_of_month(&grid.content(row, months).value) else {
            continue;
        };
        if of != year {
            continue;
        }
        for column in months + 1..=last_column {
            let value = grid.content(row, column).value;
            let entry = rate(&text(grid, head, column), month, value, (row, column));
            if here.0.contains_key(&entry.about.to_lowercase()) {
                entries.add(entry);
            }
        }
    }
    Ok(entries)
}

/// The workbook's table with shares per vendor and account.
struct ShareTable {
    head: u32,
    /// Company, vendor and currency.
    names: [u32; 3],
    accounts: Vec<(u32, String)>,
}

impl ShareTable {
    fn find(grid: &impl Grid) -> Result<Self, CoreError> {
        let (head, names) = columns(grid, [COMPANY_NAME, VENDOR, CURRENCY])?;
        let accounts = |row: u32| -> Vec<(u32, String)> {
            (names[2] + 1..=grid.size().1)
                .filter_map(|column| match grid.content(row, column).value {
                    Value::Number(number)
                        if number.is_integer() && number >= Decimal::from(FIRST_ACCOUNT) =>
                    {
                        Some((column, text(grid, row, column)))
                    }
                    _ => None,
                })
                .collect()
        };
        // With a period per column, the accounts stand one row higher.
        let accounts = [head, head - 1]
            .into_iter()
            .map(accounts)
            .find(|accounts| !accounts.is_empty())
            .ok_or(CoreError::MissingHeader("list of accounts"))?;
        Ok(Self {
            head,
            names,
            accounts,
        })
    }

    fn entries(&self, grid: &impl Grid) -> Entries {
        let mut entries = Entries::default();
        for row in self.head + 1..=grid.size().0 {
            let names = self.names.map(|column| text(grid, row, column));
            if names.iter().any(String::is_empty) {
                continue;
            }
            for (column, account) in &self.accounts {
                entries.add(share(
                    &names.join(", "),
                    account,
                    grid.content(row, *column).value,
                    (row, *column),
                ));
            }
        }
        entries
    }
}

fn share(names: &str, account: &str, value: Value, cell: (u32, u32)) -> Entry {
    Entry {
        about: format!("{names}, account {account}"),
        month: None,
        value,
        cell,
    }
}

/// The shares of the accounts that the workbook's table lists.
fn bookings(
    grid: &impl Grid,
    table: &ShareTable,
    quarter: Quarter,
    since_january: bool,
) -> Result<Entries, CoreError> {
    let (head, [company, vendor, currency, quarters, account, years, amount]) = columns(
        grid,
        [
            COMPANY_NAME,
            VENDOR,
            CURRENCY,
            "Quarter",
            "G/L Account",
            YEAR,
            "Amount in document currency",
        ],
    )?;
    let listed: BTreeSet<&str> = table
        .accounts
        .iter()
        .map(|(_, account)| account.as_str())
        .collect();
    let year = quarter.year().to_string();
    let mut sums: BTreeMap<String, BTreeMap<String, Decimal>> = BTreeMap::new();
    for row in head + 1..=grid.size().0 {
        let of: Option<u8> = text(grid, row, quarters).parse().ok();
        let counts =
            of.is_some_and(|of| of == quarter.number() || (since_january && of < quarter.number()));
        if !counts || text(grid, row, years) != year {
            continue;
        }
        let account = text(grid, row, account);
        if !listed.contains(account.as_str()) {
            continue;
        }
        if let Value::Number(amount) = grid.content(row, amount).value {
            let names = [company, vendor, currency].map(|column| text(grid, row, column));
            *sums
                .entry(names.join(", "))
                .or_default()
                .entry(account)
                .or_default() += amount;
        }
    }
    let mut entries = Entries::default();
    for (names, accounts) in sums {
        let total: Decimal = accounts.values().sum();
        for (account, amount) in accounts {
            if let Some(part) = amount.checked_div(total) {
                entries.add(share(&names, &account, Value::Number(part), (0, 0)));
            }
        }
    }
    Ok(entries)
}

fn talks<G: Grid>(workbook: &G, source: &G, year: u16) -> Result<(Entries, Entries), CoreError> {
    let here = Talks::find(workbook)?;
    let there = Talks::find(source)?;
    let shared: BTreeSet<&String> = here
        .fields
        .keys()
        .filter(|name| there.fields.contains_key(*name))
        .collect();
    Ok((
        here.entries(workbook, year, &shared),
        there.entries(source, year, &shared),
    ))
}

/// The columns of a sheet with the yearly agreements.
struct Talks {
    head: u32,
    /// Organisation, supplier and year.
    names: [u32; 3],
    fields: BTreeMap<String, u32>,
}

impl Talks {
    fn find(grid: &impl Grid) -> Result<Self, CoreError> {
        let (head, names) = columns(grid, [ORGANISATION, SUPPLIER, "Year"])?;
        let fields = (1..=grid.size().1)
            .filter(|column| !names.contains(column))
            .map(|column| (text(grid, head, column), column))
            .filter(|(name, _)| !name.is_empty())
            .collect();
        Ok(Self {
            head,
            names,
            fields,
        })
    }

    fn entries(&self, grid: &impl Grid, year: u16, shared: &BTreeSet<&String>) -> Entries {
        let year = year.to_string();
        let mut entries = Entries::default();
        for row in self.head + 1..=grid.size().0 {
            let [organisation, supplier, of] = self.names.map(|column| text(grid, row, column));
            if of != year || supplier.is_empty() {
                continue;
            }
            for (name, &column) in &self.fields {
                if shared.contains(name) {
                    entries.add(Entry {
                        about: format!("{supplier}, {organisation}, {name}"),
                        month: None,
                        value: grid.content(row, column).value,
                        cell: (row, column),
                    });
                }
            }
        }
        entries
    }
}

/// True if the sheet has the names of the growth table but no figures.
pub(super) fn lost_growth(grid: &impl Grid) -> Result<bool, CoreError> {
    let (head, _) = columns(grid, [SUPPLIER, ORGANISATION])?;
    Ok(!(1..=grid.size().1).any(|column| text(grid, head, column).starts_with(NET_SALES)))
}

fn growth(grid: &impl Grid) -> Result<Entries, CoreError> {
    let (head, [supplier, organisation]) = columns(grid, [SUPPLIER, ORGANISATION])?;
    let (last_row, last_column) = grid.size();
    let sales: Vec<(u32, String)> = (1..=last_column)
        .map(|column| (column, text(grid, head, column)))
        .filter(|(_, header)| header.starts_with(NET_SALES))
        .collect();
    let mut entries = Entries::default();
    for row in head + 1..=last_row {
        let (supplier, organisation) = (text(grid, row, supplier), text(grid, row, organisation));
        if supplier.is_empty() {
            continue;
        }
        for (column, header) in &sales {
            entries.add(Entry {
                about: format!("{supplier}, {organisation}, {header}"),
                month: None,
                value: grid.content(row, *column).value,
                cell: (row, *column),
            });
        }
    }
    Ok(entries)
}

/// True for a sheet with the weights sold.
pub(super) fn has_weights(grid: &impl Grid) -> bool {
    columns(grid, ["ap_id", "article", "article_weight"]).is_ok()
}

fn weights_here(grid: &impl Grid, year: u16) -> Result<Entries, CoreError> {
    let headers = [year - 1, year].map(|year| format!("total_weight_{year}_ytd"));
    let (head, [id, name, last, this]) =
        columns(grid, ["ap_id", "article", &headers[0], &headers[1]])?;
    Ok(weights(
        grid,
        head,
        [id, name],
        [(year - 1, last), (year, this)],
    ))
}

fn weights_there(grid: &impl Grid, year: u16) -> Result<Entries, CoreError> {
    let headers = [year - 1, year].map(|year| format!("{year} kg"));
    let (head, [last, this]) = columns(grid, [&headers[0], &headers[1]])?;
    // The articles have a header of their own, further down.
    let (_, [id]) = columns(grid, ["PhyA - Physical Article"])?;
    Ok(weights(
        grid,
        head,
        [id, id + 1],
        [(year - 1, last), (year, this)],
    ))
}

fn weights(grid: &impl Grid, head: u32, [id, name]: [u32; 2], years: [(u16, u32); 2]) -> Entries {
    let mut entries = Entries::default();
    for row in head + 1..=grid.size().0 {
        let id = text(grid, row, id);
        // Totals and further headers are no articles.
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        for (year, column) in years {
            let about = format!("{id} {}, {year}", text(grid, row, name));
            let entry = Entry {
                about,
                month: None,
                value: grid.content(row, column).value,
                cell: (row, column),
            };
            // An article's name can be written differently.
            entries.add_as(format!("{id}, {year}"), entry);
        }
    }
    entries
}

/// True for the figure of a month after the quarter.
pub(super) fn is_running(month: Option<u8>, quarter: Quarter) -> bool {
    month.is_some_and(|month| month > quarter.months()[2])
}
