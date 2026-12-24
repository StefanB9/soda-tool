//! Shares per VAT account.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;

use super::{COMPANY_NAME, CURRENCY, Names, VENDOR, YEAR, columns};
use crate::{
    error::CoreError,
    layout::{Grid, Value, text},
    quarter::Quarter,
    source::{Entries, Entry},
};

/// Accounts have six digits; other numbers above a table are periods.
const FIRST_ACCOUNT: u32 = 100_000;

/// The workbook's table with shares per vendor and account.
pub(super) struct ShareTable {
    head: u32,
    /// Company, vendor and currency.
    names: [u32; 3],
    accounts: Vec<(u32, String)>,
}

impl ShareTable {
    pub(super) fn find(grid: &impl Grid) -> Result<Self, CoreError> {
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

    pub(super) fn entries(&self, grid: &impl Grid) -> Entries {
        let suppliers = Names::find(grid, self.head);
        let mut entries = Entries::default();
        for row in self.head + 1..=grid.size().0 {
            let names = self.names.map(|column| text(grid, row, column));
            if names.iter().any(String::is_empty) {
                continue;
            }
            let supplier = suppliers.prefix(grid, row);
            for (column, account) in &self.accounts {
                entries.add_named(
                    &supplier,
                    share(
                        &names.join(", "),
                        account,
                        grid.content(row, *column).value,
                        (row, *column),
                    ),
                );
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
pub(super) fn bookings(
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
    let suppliers = Names::find(grid, head);
    let mut sums: BTreeMap<String, (String, BTreeMap<String, Decimal>)> = BTreeMap::new();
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
            let (_, accounts) = sums
                .entry(names.join(", "))
                .or_insert_with(|| (suppliers.prefix(grid, row), BTreeMap::new()));
            *accounts.entry(account).or_default() += amount;
        }
    }
    let mut entries = Entries::default();
    for (names, (supplier, accounts)) in sums {
        let total: Decimal = accounts.values().sum();
        for (account, amount) in accounts {
            if let Some(part) = amount.checked_div(total) {
                entries.add_named(
                    &supplier,
                    share(&names, &account, Value::Number(part), (0, 0)),
                );
            }
        }
    }
    Ok(entries)
}
