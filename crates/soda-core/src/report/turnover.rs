//! The turnover report: a block per country, product groups by month and rate.

use rust_decimal::Decimal;

use super::{Report, ReportLine, ReportedVat, amount};
use crate::{
    country::Country,
    error::CoreError,
    layout::{Grid, HEADER_ROWS, Value, text},
};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// What stands before the country's name.
const CENTRE: &str = "Fulfilment centre(s)";

/// Reads a turnover report; `None` if the sheet is none.
pub(super) fn read(grid: &impl Grid) -> Result<Option<Report>, CoreError> {
    let title = text(grid, 1, 1);
    let Some(year) = title.strip_prefix("Turnover Report ").and_then(year) else {
        return Ok(None);
    };
    let (last_row, last_column) = grid.size();
    let blocks: Vec<u32> = (1..=last_row)
        .filter(|&row| text(grid, row, 2).starts_with(CENTRE))
        .collect();
    if blocks.is_empty() {
        return Ok(None);
    }
    let labels: Vec<String> = (2..=last_column)
        .map(|column| text(grid, 1, column))
        .collect();
    // The currency's label also separates the supplier's name from it.
    let split = labels
        .iter()
        .position(|label| label == "Currency:")
        .ok_or(CoreError::MissingHeader("currency"))?;
    let (before, after) = labels.split_at(split);
    let filled = |label: &&String| !label.is_empty();
    let mut lines = Vec::new();
    for &block in &blocks {
        block_lines(grid, block, &mut lines);
    }
    Ok(Some(Report {
        supplier: before.iter().find(filled).cloned(),
        year,
        currency: after
            .iter()
            .skip(1)
            .find(filled)
            .cloned()
            .ok_or(CoreError::MissingHeader("currency"))?,
        lines,
        stated_total: stated_total(grid),
    }))
}

/// Reads the start of "2026 for Supplier:".
fn year(text: &str) -> Option<u16> {
    text.split_whitespace().next()?.parse().ok()
}

/// The month of each column below a row of month names. A name stands over
/// the first of its columns; the quarters' and the year's totals follow.
fn months(grid: &impl Grid, row: u32) -> Vec<(u32, u8)> {
    let mut current = None;
    (2..=grid.size().1)
        .filter_map(|column| {
            let name = text(grid, row, column);
            if !name.is_empty() {
                current = (1..).zip(MONTHS).find(|(_, month)| *month == name);
            }
            current.map(|(month, _)| (column, month))
        })
        .collect()
}

/// The lines of the country's block that starts at `block`.
fn block_lines(grid: &impl Grid, block: u32, lines: &mut Vec<ReportLine>) {
    let centre = text(grid, block, 2);
    let place = centre.strip_prefix(CENTRE).unwrap_or(&centre).trim();
    let country = Country::from_name(place);
    let columns: Vec<(u32, u8, ReportedVat)> = months(grid, block + 1)
        .into_iter()
        .map(|(column, month)| {
            let vat = match grid.content(block + 2, column).value {
                Value::Number(share) => {
                    ReportedVat::Rate((share.round_dp(4) * Decimal::ONE_HUNDRED).normalize())
                }
                _ => ReportedVat::Unknown,
            };
            (column, month, vat)
        })
        .collect();
    for row in block + 3..=grid.size().0 {
        let group = text(grid, row, 1);
        if group == "Total" || text(grid, row, 2).starts_with(CENTRE) {
            break;
        }
        for &(column, month, vat) in &columns {
            if let Some(amount) = amount(grid, row, column).filter(|amount| !amount.is_zero()) {
                lines.push(ReportLine {
                    group: group.clone(),
                    place: place.to_owned(),
                    country,
                    month,
                    vat,
                    amount,
                });
            }
        }
    }
}

/// The sum of the monthly totals over all countries.
fn stated_total(grid: &impl Grid) -> Option<Decimal> {
    let row =
        (2..=grid.size().0.min(HEADER_ROWS)).find(|&row| text(grid, row, 1) == "Total (Month)")?;
    Some(
        months(grid, row - 1)
            .into_iter()
            .filter_map(|(column, _)| amount(grid, row, column))
            .sum(),
    )
}
