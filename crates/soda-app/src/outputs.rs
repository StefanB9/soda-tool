//! What is still open for accounting and what the user ticked.

pub(crate) mod corrections;
pub(crate) mod files;
pub(crate) mod past;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod words;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    sync::Arc,
};

use rust_decimal::Decimal;
use soda_core::{
    Layout, OutputBook, OutputCondition, OutputItem, OutputKind, Progress, Quarter, ServiceCodes,
    items,
};
use soda_excel::Workbook;
use soda_store::{Accepted, Output, Recorded, SavedCorrection};

use self::{
    corrections::Reason,
    files::{OpenedBook, Order},
};
use crate::{calculation::CalculationList, invoices::Invoices};

/// The lists of amounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutputTab {
    /// Never invoiced; can go into a file.
    Ready,
    /// Changed since it was invoiced; needs a reason and a tick.
    Changed,
    /// Something has to be settled first.
    Held,
    /// Invoiced.
    Done,
    /// SAP shows something else than the files.
    Mismatch,
}

impl OutputTab {
    /// All of them, in order.
    pub(crate) const ALL: [Self; 5] = [
        Self::Ready,
        Self::Changed,
        Self::Held,
        Self::Done,
        Self::Mismatch,
    ];
}

/// The ticked amounts of one kind and currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Total {
    pub(crate) kind: OutputKind,
    pub(crate) currency: String,
    /// The number of conditions and quarters.
    pub(crate) count: usize,
    pub(crate) amount: Decimal,
}

/// Every amount due up to the workbook's quarter.
#[derive(Debug, Clone)]
pub(crate) struct OutputList {
    workbook: Arc<Workbook>,
    book: Arc<OutputBook>,
    /// Conditions where the app and Excel differ and nobody accepted it.
    doubted: BTreeSet<String>,
    /// The oldest first.
    files: Vec<Output>,
    items: Vec<OutputItem>,
    /// By quarter, then the oldest first.
    corrections: Vec<SavedCorrection>,
    invoices: Invoices,
    /// The ticks the user set or removed.
    ticks: HashMap<(usize, Quarter), bool>,
}

impl OutputList {
    /// The amounts of an opened workbook, with what the database remembers.
    pub(crate) fn new(
        opened: OpenedBook,
        files: Vec<Output>,
        accepted: Vec<Accepted>,
        recorded: Recorded,
        corrections: Vec<SavedCorrection>,
        invoices: Invoices,
    ) -> Self {
        let quarter = opened.book.quarter;
        let book = invoices.apply(&opened.book, &opened.calculation);
        let conditions = CalculationList::new(opened.calculation, quarter, accepted, recorded);
        let mut list = Self {
            workbook: Arc::new(opened.workbook),
            book: Arc::new(book),
            doubted: conditions.unconfirmed(),
            files: Vec::new(),
            items: Vec::new(),
            corrections,
            invoices,
            ticks: HashMap::new(),
        };
        list.set_files(files);
        list
    }

    /// Looks again what is open with these files.
    pub(crate) fn set_files(&mut self, files: Vec<Output>) {
        let mut billed: Vec<_> = files
            .iter()
            .filter(|output| output.used)
            .map(|output| output.file.lines.clone())
            .collect();
        self.invoices.follow(&mut billed);
        self.items = items(&self.book, self.book.quarter, &billed, &self.doubted);
        self.files = files;
    }

    /// Where the invoiced amounts come from.
    pub(crate) fn invoices(&self) -> &Invoices {
        &self.invoices
    }

    /// The files, the oldest first.
    pub(crate) fn files(&self) -> &[Output] {
        &self.files
    }

    /// The quarter the workbook is set to.
    pub(crate) fn quarter(&self) -> Quarter {
        self.book.quarter
    }

    /// An amount and its condition.
    pub(crate) fn line(&self, index: usize) -> Option<(&OutputItem, &OutputCondition)> {
        let item = self.items.get(index)?;
        Some((item, self.book.conditions.get(item.condition)?))
    }

    /// The positions of a list's amounts; `search` narrows them down to a
    /// supplier or a condition.
    pub(crate) fn shown(&self, tab: OutputTab, search: &str) -> Vec<usize> {
        let search = search.trim().to_lowercase();
        let fits = |condition: &OutputCondition| {
            [&condition.supplier, &condition.id, &condition.description]
                .iter()
                .any(|text| text.to_lowercase().contains(&search))
        };
        (0..self.items.len())
            .filter(|&index| {
                self.line(index).is_some_and(|(item, condition)| {
                    let belongs = if tab == OutputTab::Mismatch {
                        item.mismatch.is_some()
                    } else {
                        tab == tab_of(item)
                    };
                    belongs && (search.is_empty() || fits(condition))
                })
            })
            .collect()
    }

    /// True if the amount goes into a file.
    pub(crate) fn is_ticked(&self, index: usize) -> bool {
        self.items.get(index).is_some_and(|item| {
            let tick = self.ticks.get(&(item.condition, item.quarter)).copied();
            match tab_of(item) {
                OutputTab::Ready => tick.unwrap_or(true),
                OutputTab::Changed => {
                    tick.unwrap_or(false) && matches!(self.reason(index), Reason::Given(_))
                }
                _ => false,
            }
        })
    }

    /// Sets or removes a tick.
    pub(crate) fn tick(&mut self, index: usize, ticked: bool) {
        if let Some(item) = self.items.get(index) {
            self.ticks.insert((item.condition, item.quarter), ticked);
        }
    }

    /// Sets the ticks of the supplier's amounts that were never invoiced, or
    /// removes all of the supplier's ticks.
    pub(crate) fn tick_supplier(&mut self, index: usize, ticked: bool) {
        let Some(supplier) = self
            .line(index)
            .map(|(_, condition)| condition.supplier.clone())
        else {
            return;
        };
        for index in 0..self.items.len() {
            let change = self.line(index).is_some_and(|(item, condition)| {
                condition.supplier == supplier && (!ticked || tab_of(item) == OutputTab::Ready)
            });
            if change {
                self.tick(index, ticked);
            }
        }
    }

    /// What goes into the files.
    pub(crate) fn chosen(&self) -> Vec<&OutputItem> {
        self.items
            .iter()
            .enumerate()
            .filter(|&(index, _)| self.is_ticked(index))
            .map(|(_, item)| item)
            .collect()
    }

    /// The ticked amounts by kind and currency.
    pub(crate) fn totals(&self) -> Vec<Total> {
        let mut totals: BTreeMap<(OutputKind, &str), (usize, Decimal)> = BTreeMap::new();
        for item in self.chosen() {
            if let (Some(condition), Progress::Open(billing)) =
                (self.book.conditions.get(item.condition), &item.state)
            {
                let total = totals
                    .entry((condition.kind, &condition.currency))
                    .or_default();
                total.0 += 1;
                total.1 += billing.amount;
            }
        }
        totals
            .into_iter()
            .map(|((kind, currency), (count, amount))| Total {
                kind,
                currency: currency.to_owned(),
                count,
                amount,
            })
            .collect()
    }

    /// Everything needed to write the files in the background.
    pub(crate) fn order(
        &self,
        path: PathBuf,
        layouts: Vec<Layout>,
        codes: ServiceCodes,
        day: u32,
    ) -> Order {
        Order {
            path,
            workbook: Arc::clone(&self.workbook),
            book: Arc::clone(&self.book),
            items: self.chosen().into_iter().cloned().collect(),
            layouts,
            codes,
            day,
        }
    }
}

fn tab_of(item: &OutputItem) -> OutputTab {
    match &item.state {
        Progress::Open(_) if item.invoiced.is_none() => OutputTab::Ready,
        Progress::Open(_) => OutputTab::Changed,
        Progress::Held(_) => OutputTab::Held,
        Progress::Done => OutputTab::Done,
    }
}
