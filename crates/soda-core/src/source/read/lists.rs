//! Lists with a line per supplier or article.

use std::collections::{BTreeMap, BTreeSet};

use super::{ORGANISATION, SUPPLIER, columns};
use crate::{
    error::CoreError,
    layout::{Grid, text},
    source::{Entries, Entry},
};

const NET_SALES: &str = "Sum of Net Sales";

pub(super) fn talks<G: Grid>(
    workbook: &G,
    source: &G,
    year: u16,
) -> Result<(Entries, Entries), CoreError> {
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
pub(in crate::source) fn lost_growth(grid: &impl Grid) -> Result<bool, CoreError> {
    let (head, _) = columns(grid, [SUPPLIER, ORGANISATION])?;
    Ok(!(1..=grid.size().1).any(|column| text(grid, head, column).starts_with(NET_SALES)))
}

pub(super) fn growth(grid: &impl Grid) -> Result<Entries, CoreError> {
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
pub(in crate::source) fn has_weights(grid: &impl Grid) -> bool {
    columns(grid, ["ap_id", "article", "article_weight"]).is_ok()
}

pub(super) fn weights_here(grid: &impl Grid, year: u16) -> Result<Entries, CoreError> {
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

pub(super) fn weights_there(grid: &impl Grid, year: u16) -> Result<Entries, CoreError> {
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
