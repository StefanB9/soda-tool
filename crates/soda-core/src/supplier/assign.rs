//! Suggests where a report belongs, from the figures already in the workbook.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use rust_decimal::Decimal;

use super::{CellState, SupplierChoices, SupplierRow, Workbook, plan::plan};
use crate::{
    country::Country,
    detail::DetailColumns,
    quarter::Quarter,
    report::Report,
    row::Figure,
    same_amount,
    suggest::{NameMatch, compare_names, letters},
};

/// Every combination of groups is tried, so that more would take too long.
const MOST_GROUPS: usize = 12;

/// Where a report's product groups could belong.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowSuggestion {
    /// The rows' name by product group.
    pub rows: BTreeMap<String, String>,
    /// How many figures in the workbook, one per row and country, the report
    /// explains to the cent.
    pub matches: usize,
}

/// Suggests the rows of one supplier for a report's product groups.
pub fn suggest_rows(
    report: &Report,
    supplier_id: &str,
    rows: &[SupplierRow],
    columns: &DetailColumns,
) -> RowSuggestion {
    let groups: Vec<&str> = report
        .lines
        .iter()
        .map(|line| line.group.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let own = || rows.iter().filter(|row| row.key.supplier_id == supplier_id);
    let names: BTreeSet<&str> = own().map(|row| row.name.as_str()).collect();
    // The rows with the most explained figures choose first.
    let mut explained: Vec<(usize, &str, Vec<&str>)> = names
        .iter()
        .filter_map(|&name| {
            let figures: Vec<Known> = own()
                .filter(|row| row.name == name)
                .flat_map(|row| known(report, row, columns, &groups))
                .collect();
            let (matches, chosen) = best_groups(&figures, &groups)?;
            Some((matches, name, chosen))
        })
        .collect();
    explained.sort_by_key(|(matches, ..)| Reverse(*matches));
    let mut suggestion = RowSuggestion::default();
    for (matches, name, chosen) in explained {
        if chosen
            .iter()
            .any(|group| suggestion.rows.contains_key(*group))
        {
            continue;
        }
        suggestion.matches += matches;
        for group in chosen {
            suggestion.rows.insert(group.to_owned(), name.to_owned());
        }
    }
    for group in groups {
        if !suggestion.rows.contains_key(group)
            && let Some(name) = by_name(group, &names)
        {
            suggestion.rows.insert(group.to_owned(), name.to_owned());
        }
    }
    suggestion
}

/// A figure in the workbook, and what each product group could add to it.
struct Known {
    figure: Decimal,
    parts: Vec<Decimal>,
}

/// The figures of a row by quarter and country, over all VAT columns, as far
/// as the report has all of the months.
fn known(
    report: &Report,
    row: &SupplierRow,
    columns: &DetailColumns,
    groups: &[&str],
) -> Vec<Known> {
    let mut figures: BTreeMap<(u8, Country), Decimal> = BTreeMap::new();
    for column in columns.iter() {
        if let Some(Figure::Number(amount)) = row.figures.get(&column.column) {
            *figures.entry((column.quarter, column.country)).or_default() += *amount;
        }
    }
    figures
        .into_iter()
        .filter(|(_, figure)| !figure.is_zero())
        .filter_map(|((quarter, country), figure)| {
            let months: Vec<u8> = (quarter * 3 - 2..=quarter * 3)
                .filter(|month| row.months.contains(month))
                .collect();
            let complete = months
                .iter()
                .all(|month| report.lines.iter().any(|line| line.month == *month));
            if months.is_empty() || !complete {
                return None;
            }
            let mut parts = vec![Decimal::ZERO; groups.len()];
            for line in &report.lines {
                if line.country == Some(country)
                    && months.contains(&line.month)
                    && let Ok(at) = groups.binary_search(&line.group.as_str())
                    && let Some(part) = parts.get_mut(at)
                {
                    *part += line.amount;
                }
            }
            Some(Known { figure, parts })
        })
        .collect()
}

/// The fewest groups that together explain the most figures.
fn best_groups<'a>(figures: &[Known], groups: &[&'a str]) -> Option<(usize, Vec<&'a str>)> {
    if groups.len() > MOST_GROUPS {
        return None;
    }
    let mut matches = vec![0_usize; 1 << groups.len()];
    let mut sums = Vec::with_capacity(matches.len());
    for known in figures {
        // The sums of all combinations: bit n of a position is group n.
        sums.clear();
        sums.push(Decimal::ZERO);
        for part in &known.parts {
            sums.extend_from_within(..);
            let half = sums.len() / 2;
            for sum in sums.iter_mut().skip(half) {
                *sum += part;
            }
        }
        for (count, sum) in matches.iter_mut().zip(&sums) {
            *count += usize::from(same_amount(*sum, known.figure));
        }
    }
    let (chosen, count) = matches
        .into_iter()
        .enumerate()
        .skip(1)
        .max_by_key(|(chosen, count)| (*count, Reverse(chosen.count_ones())))?;
    let groups = groups
        .iter()
        .enumerate()
        .filter(|(at, _)| chosen & (1 << at) != 0)
        .map(|(_, group)| *group)
        .collect();
    (count > 0).then_some((count, groups))
}

/// The only name there is, or the only one that mentions the group.
fn by_name<'a>(group: &str, names: &BTreeSet<&'a str>) -> Option<&'a str> {
    let group = letters(group);
    let only = |mut names: Box<dyn Iterator<Item = &'a str> + '_>| {
        names.next().filter(|_| names.next().is_none())
    };
    only(Box::new(names.iter().copied())).or_else(|| {
        only(Box::new(names.iter().copied().filter(|name| {
            group.chars().count() >= 3 && letters(name).contains(&group)
        })))
    })
}

/// Whether the VAT rates in a report explain more of the workbook's figures
/// than the quarterly split does. `choices` has the report's rows.
pub fn suggest_rates_count(
    report: &Report,
    supplier_id: &str,
    workbook: Workbook<'_>,
    choices: &SupplierChoices,
) -> bool {
    let same = |rates_count| {
        let mut choices = choices.clone();
        choices.rates_count.insert(report.key(), rates_count);
        (1..=4)
            .filter_map(|number| Quarter::new(report.year, number))
            .flat_map(|quarter| plan(supplier_id, &[report], workbook, &choices, quarter).cells)
            .filter(|cell| cell.state == CellState::Same)
            .count()
    };
    same(true) > same(false)
}

/// The supplier whose figures the report explains best, or whose name it
/// has.
pub fn suggest_supplier(
    report: &Report,
    rows: &[SupplierRow],
    columns: &DetailColumns,
) -> Option<String> {
    let suppliers: BTreeMap<&str, &str> = rows
        .iter()
        .map(|row| (row.key.supplier_id.as_str(), row.supplier.as_str()))
        .collect();
    let reported = report.supplier.as_deref().unwrap_or_default();
    suppliers
        .into_iter()
        .map(|(id, name)| {
            let matches = suggest_rows(report, id, rows, columns).matches;
            (matches, compare_names(name, reported), id)
        })
        .filter(|(matches, name, _)| *matches > 0 || *name >= NameMatch::Similar)
        .max()
        .map(|(.., id)| id.to_owned())
}
