//! The review of supplier reports, without any window.

mod entry;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use soda_core::{
    GroupKey, NewFigure, Open, Quarter, Report, SupplierChoices, Vat, VatKey, plan,
    suggest_rates_count, suggest_rows, suggest_supplier,
};

pub(crate) use self::entry::{Entry, EntryState, Item};
use crate::{book::SupplierSheets, session::Tab, text};

/// An opened report.
#[derive(Debug, Clone)]
pub(crate) struct ReportFile {
    /// The file's name.
    pub(crate) name: String,
    /// What it says.
    pub(crate) report: Report,
}

/// Where a report's figures go: the user's choices, and suggestions for the
/// rest.
#[derive(Debug, Clone, Default)]
struct Guess {
    supplier: Option<String>,
    rows: BTreeMap<String, String>,
    rates_count: bool,
    /// The figures in the workbook that speak for it.
    matches: usize,
}

/// A review of the reports for one quarter.
#[derive(Debug, Clone)]
pub(crate) struct ReportReview {
    sheets: SupplierSheets,
    files: Vec<ReportFile>,
    /// What the user confirmed, for these and other reports.
    choices: SupplierChoices,
    guesses: Vec<Guess>,
    quarter: Quarter,
    /// The ticks the user set or removed, by row and column.
    ticks: BTreeMap<(u32, u32), bool>,
    entries: Vec<Entry>,
}

impl ReportReview {
    /// A review of `quarter`. Compares the reports with the whole workbook,
    /// so it belongs in the background.
    pub(crate) fn new(
        sheets: SupplierSheets,
        files: Vec<ReportFile>,
        choices: SupplierChoices,
        quarter: Quarter,
    ) -> Self {
        let mut review = Self {
            guesses: vec![Guess::default(); files.len()],
            sheets,
            files,
            choices,
            quarter,
            ticks: BTreeMap::new(),
            entries: Vec::new(),
        };
        for file in 0..review.files.len() {
            review.guess(file);
        }
        review.refresh();
        review
    }

    /// The opened reports.
    pub(crate) fn files(&self) -> &[ReportFile] {
        &self.files
    }

    /// The workbook's rows and columns.
    pub(crate) fn sheets(&self) -> &SupplierSheets {
        &self.sheets
    }

    /// What to save after a change.
    pub(crate) fn choices(&self) -> &SupplierChoices {
        &self.choices
    }

    /// Every line of the review.
    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The quarter being filled.
    pub(crate) fn quarter(&self) -> Quarter {
        self.quarter
    }

    /// Changes to another quarter; ticks start afresh.
    pub(crate) fn set_quarter(&mut self, quarter: Quarter) {
        self.quarter = quarter;
        self.ticks.clear();
        self.refresh();
    }

    /// The workbook's supplier for a report, confirmed or suggested.
    pub(crate) fn supplier(&self, file: usize) -> Option<&str> {
        let key = self.files.get(file)?.report.key();
        self.choices
            .suppliers
            .get(&key)
            .or(self.guesses.get(file)?.supplier.as_ref())
            .map(String::as_str)
    }

    /// The rows' name for a product group, confirmed or suggested.
    pub(crate) fn row_name(&self, file: usize, group: &str) -> Option<&str> {
        self.choices
            .rows
            .get(&self.group_key(file, group)?)
            .or_else(|| self.guesses.get(file)?.rows.get(group))
            .map(String::as_str)
    }

    /// Whether a report's VAT rates count, confirmed or suggested.
    pub(crate) fn rates_count(&self, file: usize) -> bool {
        let saved = self
            .files
            .get(file)
            .and_then(|file| self.choices.rates_count.get(&file.report.key()));
        saved.copied().unwrap_or_else(|| {
            self.guesses
                .get(file)
                .is_some_and(|guess| guess.rates_count)
        })
    }

    /// True if the user confirmed where everything in a report belongs.
    pub(crate) fn is_confirmed(&self, file: usize) -> bool {
        self.files.get(file).is_some_and(|opened| {
            self.choices.suppliers.contains_key(&opened.report.key())
                && groups(&opened.report).iter().all(|group| {
                    self.group_key(file, group)
                        .is_some_and(|key| self.choices.rows.contains_key(&key))
                })
        })
    }

    /// Chooses the supplier; the product groups start afresh.
    pub(crate) fn set_supplier(&mut self, file: usize, supplier_id: String) {
        let Some(key) = self.files.get(file).map(|file| file.report.key()) else {
            return;
        };
        self.choices.rows.retain(|group, _| group.report != key);
        self.choices.rates_count.remove(&key);
        self.choices.suppliers.insert(key, supplier_id);
        self.guess(file);
        self.refresh();
    }

    /// Chooses the rows for a product group.
    pub(crate) fn set_row(&mut self, file: usize, group: &str, name: String) {
        if let Some(key) = self.group_key(file, group) {
            self.choices.rows.insert(key, name);
            self.refresh();
        }
    }

    /// Chooses whether a report's VAT rates count.
    pub(crate) fn set_rates_count(&mut self, file: usize, count: bool) {
        if let Some(file) = self.files.get(file) {
            self.choices.rates_count.insert(file.report.key(), count);
            self.refresh();
        }
    }

    /// Chooses the VAT column, or leaves it to the rule again.
    pub(crate) fn set_vat(&mut self, key: VatKey, vat: Option<Vat>) {
        match vat {
            Some(vat) => self.choices.vats.insert(key, vat),
            None => self.choices.vats.remove(&key),
        };
        self.refresh();
    }

    /// Confirms what is chosen and suggested for a report.
    pub(crate) fn confirm(&mut self, file: usize) {
        self.choices = self.with_guesses(&[file]);
        self.refresh();
    }

    /// The unconfirmed reports that the workbook's figures speak for.
    pub(crate) fn supported(&self) -> Vec<usize> {
        self.files
            .iter()
            .zip(&self.guesses)
            .enumerate()
            .filter(|(index, (file, guess))| {
                guess.matches > 0
                    && !self.is_confirmed(*index)
                    && groups(&file.report)
                        .iter()
                        .all(|group| self.row_name(*index, group).is_some())
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Ticks or unticks a cell, if it can be filled.
    pub(crate) fn tick(&mut self, index: usize, ticked: bool) {
        if let Some(entry) = self.entries.get_mut(index)
            && entry.fillable
            && let Item::Cell(cell) = &entry.item
        {
            entry.ticked = ticked;
            self.ticks.insert((cell.row, cell.column), ticked);
        }
    }

    /// The figures to write, by row and column.
    pub(crate) fn figures(&self) -> Vec<(u32, u32, NewFigure)> {
        self.entries
            .iter()
            .filter(|entry| entry.ticked)
            .filter_map(|entry| match &entry.item {
                Item::Cell(cell) => Some((cell.row, cell.column, NewFigure::Number(cell.amount))),
                _ => None,
            })
            .collect()
    }

    /// True if the workbook's split is not set to the quarter being filled.
    pub(crate) fn split_mismatch(&self) -> bool {
        self.sheets.split.quarter() != Some(self.quarter)
    }

    /// The positions of a list's entries that contain every word of
    /// `search`.
    pub(crate) fn shown(&self, tab: Tab, search: &str) -> Vec<usize> {
        let search = search.to_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.is_in(tab))
            .filter(|(_, entry)| {
                let text = entry.search_text();
                words.iter().all(|word| text.contains(word))
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn group_key(&self, file: usize, group: &str) -> Option<GroupKey> {
        Some(GroupKey {
            report: self.files.get(file)?.report.key(),
            group: group.to_owned(),
        })
    }

    /// Looks for what the workbook's figures say about a report.
    fn guess(&mut self, file: usize) {
        let Some(report) = self.files.get(file).map(|file| &file.report) else {
            return;
        };
        let SupplierSheets { rows, columns, .. } = &self.sheets;
        let supplier = self
            .choices
            .suppliers
            .get(&report.key())
            .cloned()
            .or_else(|| suggest_supplier(report, rows, columns));
        let Some(id) = supplier else { return };
        let found = suggest_rows(report, &id, rows, columns);
        let mut choices = self.choices.clone();
        for (group, name) in &found.rows {
            let key = GroupKey {
                report: report.key(),
                group: group.clone(),
            };
            choices.rows.entry(key).or_insert_with(|| name.clone());
        }
        let guess = Guess {
            rates_count: suggest_rates_count(report, &id, self.sheets.workbook(), &choices),
            supplier: Some(id),
            rows: found.rows,
            matches: found.matches,
        };
        if let Some(place) = self.guesses.get_mut(file) {
            *place = guess;
        }
    }

    /// The choices with these reports' suggestions for whatever is not
    /// chosen.
    fn with_guesses(&self, files: &[usize]) -> SupplierChoices {
        let mut choices = self.choices.clone();
        for &index in files {
            let (Some(file), Some(supplier)) = (self.files.get(index), self.supplier(index)) else {
                continue;
            };
            let report = file.report.key();
            choices
                .suppliers
                .insert(report.clone(), supplier.to_owned());
            choices
                .rates_count
                .insert(report.clone(), self.rates_count(index));
            for group in groups(&file.report) {
                if let Some(name) = self.row_name(index, group) {
                    let key = GroupKey {
                        report: report.clone(),
                        group: group.to_owned(),
                    };
                    choices.rows.insert(key, name.to_owned());
                }
            }
        }
        choices
    }

    /// Works out every entry again.
    fn refresh(&mut self) {
        let all: Vec<usize> = (0..self.files.len()).collect();
        let choices = self.with_guesses(&all);
        let mut suppliers: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut entries = Vec::new();
        for index in all {
            match self.supplier(index) {
                Some(id) => suppliers.entry(id).or_default().push(index),
                None => entries.push(Entry::file(index, self.file_name(index), None)),
            }
        }
        for (id, files) in suppliers {
            self.supplier_entries(id, &files, &choices, &mut entries);
        }
        self.entries = entries;
    }

    fn supplier_entries(
        &self,
        id: &str,
        files: &[usize],
        choices: &SupplierChoices,
        entries: &mut Vec<Entry>,
    ) {
        let rows = &self.sheets.rows;
        let name = rows
            .iter()
            .find(|row| row.key.supplier_id == id)
            .map_or_else(|| id.to_owned(), |row| row.supplier.clone());
        let reports: Vec<&Report> = files
            .iter()
            .filter_map(|&index| Some(&self.files.get(index)?.report))
            .collect();
        let plan = plan(id, &reports, self.sheets.workbook(), choices, self.quarter);
        let unconfirmed = files.iter().filter(|&&index| !self.is_confirmed(index));
        entries.extend(
            unconfirmed.map(|&index| Entry::file(index, self.file_name(index), Some((id, &name)))),
        );
        let confirmed = files.iter().all(|&index| self.is_confirmed(index));
        // Without a month the figures are right as far as they go, so the
        // user may still fill them.
        let blocked = plan
            .open
            .iter()
            .any(|open| !matches!(open, Open::Months(..)));
        let fillable = confirmed && !blocked;
        let complete = plan.open.is_empty();
        entries.extend(
            plan.open
                .into_iter()
                .map(|open| Entry::open(open, id, &name)),
        );
        let description = |row: u32| {
            rows.iter()
                .find(|candidate| candidate.row == row)
                .map_or_else(String::new, |row| row.key.description.clone())
        };
        for cell in plan.cells {
            let tick = self.ticks.get(&(cell.row, cell.column)).copied();
            let vat = self.header(cell.column);
            let description = description(cell.row);
            let mut entry = Entry::cell(cell, id, &name, fillable);
            entry.description = description;
            entry.vat = vat;
            entry.ticked =
                entry.fillable && tick.unwrap_or(complete && entry.state == EntryState::Ready);
            entries.push(entry);
        }
        for (row, column) in plan.unexplained {
            let amount = rows
                .iter()
                .find(|candidate| candidate.row == row)
                .and_then(|row| row.figures.get(&column)?.amount());
            let mut entry = Entry::unexplained(row, column, amount, id, &name);
            entry.description = description(row);
            entry.vat = self.header(column);
            entry.country = self
                .sheets
                .columns
                .iter()
                .find(|candidate| candidate.column == column)
                .map_or("", |column| column.country.code());
            entries.push(entry);
        }
    }

    fn header(&self, column: u32) -> String {
        self.sheets
            .columns
            .iter()
            .find(|candidate| candidate.column == column)
            .map_or_else(String::new, |column| text::vat_header(&column.header))
    }

    fn file_name(&self, file: usize) -> &str {
        self.files.get(file).map_or("", |file| &file.name)
    }
}

/// A report's product groups, each once.
pub(crate) fn groups(report: &Report) -> BTreeSet<&str> {
    report
        .lines
        .iter()
        .map(|line| line.group.as_str())
        .collect()
}
