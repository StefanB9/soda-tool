//! The closing the user works on: what is accrued and what they decided.

mod cutoff;
pub(crate) mod files;
#[cfg(test)]
pub(crate) mod tests;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use anyhow::{Context, Result};
use rust_decimal::Decimal;
use soda_core::{
    Accounts, AccrualChange, AccrualDecision, AccrualSource, Adjustment, Calculated, Calculation,
    Closing, ClosingLine, Counts, CutOff, MissingReports, Month, OutputBook, Parts, Proposals,
    Quarter, SplitLink, SummaryLine, accruals, items, no_purchases, no_purchases_key,
};
use soda_store::{AccrualFile, Recorded, Store};

pub(crate) use self::cutoff::LateLine;
use self::{
    cutoff::late_lines,
    files::{AccrualOrder, OpenedAccruals},
};
use crate::invoices::Invoices;

/// The lists of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AccrualTab {
    /// By company, type and supplier.
    Summary,
    /// The signed conditions.
    Conditions,
    /// Conditions that are not signed.
    Drafts,
    /// Suppliers' estimates.
    Estimates,
    /// What the user added.
    Adjustments,
    /// What is not as in the last file.
    Changes,
    /// What accounting has booked, and split conditions.
    Sap,
    /// Suppliers whose purchases were never reported.
    Missing,
    /// What was posted after the cut-off.
    Later,
}

impl AccrualTab {
    /// All of them, in order.
    pub(crate) const ALL: [Self; 9] = [
        Self::Summary,
        Self::Conditions,
        Self::Drafts,
        Self::Estimates,
        Self::Adjustments,
        Self::Changes,
        Self::Sap,
        Self::Missing,
        Self::Later,
    ];

    /// Where the lines of the list come from; `None` if it has no lines.
    fn source(self) -> Option<AccrualSource> {
        match self {
            Self::Conditions => Some(AccrualSource::Condition),
            Self::Drafts => Some(AccrualSource::Draft),
            Self::Estimates => Some(AccrualSource::Estimate),
            Self::Adjustments => Some(AccrualSource::Adjustment),
            Self::Summary | Self::Changes | Self::Sap | Self::Missing | Self::Later => None,
        }
    }
}

/// What the database knows about a month's closing.
#[derive(Debug, Clone, Default)]
pub(crate) struct Remembered {
    /// Only what SAP shows counts as invoiced: the books do not have an
    /// amount before that.
    invoices: Invoices,
    /// The last day whose postings count, if the user chose it.
    chosen_day: Option<u32>,
    recorded: Recorded,
    /// How many shared levels and maximums of another year are not decided.
    undecided: usize,
    decisions: BTreeMap<String, AccrualDecision>,
    /// Notes from closings before, by key.
    notes: BTreeMap<String, String>,
    adjustments: Vec<Adjustment>,
    /// Those of the closing before that nobody has answered.
    unanswered: Vec<Adjustment>,
    last: Option<AccrualFile>,
}

impl Remembered {
    /// Reads everything about a month's closing.
    pub(crate) fn read(store: &Store, month: Month) -> Result<Self> {
        Ok(Self {
            invoices: Invoices::read(store)?,
            chosen_day: store.cut_off(month)?,
            recorded: store.recorded(month.year())?,
            undecided: store.agreement_offers(month.year())?.len(),
            decisions: store.accrual_decisions(month)?,
            notes: store.earlier_accrual_notes(month)?,
            adjustments: store.adjustments(month)?,
            unanswered: store.earlier_adjustments(month)?,
            last: store.last_accrual_file(month)?,
        })
    }
}

/// The last month of a quarter, when its closing is made.
pub(crate) fn closing_month(quarter: Quarter) -> Option<Month> {
    Month::new(quarter.year(), quarter.number() * 3)
}

/// A closing with everything that decides about it.
#[derive(Debug, Clone)]
pub(crate) struct AccrualList {
    /// With the workbook's own invoiced amounts.
    original: OutputBook,
    /// With those that count.
    book: OutputBook,
    calculation: Calculation,
    proposals: Proposals,
    remembered: Remembered,
    closing: Closing,
    changes: Vec<AccrualChange>,
    missing: Vec<MissingReports>,
    /// Without SAP postings there is none.
    cut_off: Option<CutOff>,
    later: Vec<LateLine>,
}

impl AccrualList {
    /// The closing of the quarter the workbook is set to.
    pub(crate) fn open(opened: OpenedAccruals, store: &Store) -> Result<Self> {
        let month = closing_month(opened.book.quarter).context("the quarter has no month")?;
        Ok(Self::new(opened, Remembered::read(store, month)?, month))
    }

    /// The closing of a month.
    pub(crate) fn new(opened: OpenedAccruals, remembered: Remembered, month: Month) -> Self {
        let mut list = Self {
            book: opened.book.clone(),
            original: opened.book,
            calculation: opened.calculation,
            proposals: opened.proposals,
            remembered: Remembered::default(),
            closing: Closing {
                month,
                lines: Vec::new(),
            },
            changes: Vec::new(),
            missing: Vec::new(),
            cut_off: None,
            later: Vec::new(),
        };
        list.set(remembered, month);
        list
    }

    /// Puts the closing together again.
    pub(crate) fn set(&mut self, remembered: Remembered, month: Month) {
        let quarter = month.quarter();
        let agreements = remembered.recorded.agreements();
        let year: &[Calculated] = &self.calculation.conditions;
        let so_far = self.calculation.so_far(quarter).with(&agreements);
        self.cut_off = remembered.cut_off(month);
        let day = self.cut_off.map_or(u32::MAX, |cut_off| cut_off.day);
        let counted = remembered.invoices.until(day);
        self.book = counted.apply(&self.original, &self.calculation);
        self.later = late_lines(&self.book, &remembered.invoices, day, quarter);
        let items = items(&self.book, quarter, &[], &BTreeSet::new());
        let accruals = accruals(
            &self.book,
            year,
            &so_far,
            &items,
            month,
            &no_purchases(&remembered.decisions),
        );
        self.closing = Closing::new(
            &self.book,
            &accruals,
            &self.proposals,
            &remembered.decisions,
            &remembered.adjustments,
            month,
        );
        self.missing = self.closing.missing();
        self.changes = remembered
            .last
            .as_ref()
            .map_or_else(Vec::new, |last| self.closing.changes(&last.lines));
        self.remembered = remembered;
    }

    pub(crate) fn month(&self) -> Month {
        self.closing.month
    }

    pub(crate) fn closing(&self) -> &Closing {
        &self.closing
    }

    /// The quarters whose closing the workbook can show.
    pub(crate) fn quarters(&self) -> Vec<Quarter> {
        let last = self.book.quarter;
        last.earlier_in_year().chain([last]).collect()
    }

    /// The last file of this closing.
    pub(crate) fn last(&self) -> Option<&AccrualFile> {
        self.remembered.last.as_ref()
    }

    /// The adjustments of the closing before that nobody has answered.
    pub(crate) fn unanswered(&self) -> &[Adjustment] {
        &self.remembered.unanswered
    }

    pub(crate) fn adjustments(&self) -> &[Adjustment] {
        &self.remembered.adjustments
    }

    /// Where the invoiced amounts come from.
    pub(crate) fn invoices(&self) -> &Invoices {
        &self.remembered.invoices
    }

    /// The suppliers with missing purchases that fit the search, with their
    /// positions.
    pub(crate) fn missing(&self, search: &str) -> Vec<(usize, &MissingReports)> {
        self.missing
            .iter()
            .enumerate()
            .filter(|(_, one)| fits(search, &[&one.supplier]))
            .collect()
    }

    /// The key of the decision about a line of a list.
    pub(crate) fn key(&self, tab: AccrualTab, index: usize) -> Option<String> {
        if tab == AccrualTab::Missing {
            let one = self.missing.get(index)?;
            Some(no_purchases_key(&one.supplier))
        } else {
            Some(self.line(index)?.key.clone())
        }
    }

    /// How many shared levels and maximums of another year are not decided for
    /// this one.
    pub(crate) fn undecided(&self) -> usize {
        self.remembered.undecided
    }

    /// Conditions that were probably split.
    pub(crate) fn suggestions(&self) -> Vec<SplitLink> {
        self.book.split_suggestions()
    }

    /// Why a link cannot be saved.
    pub(crate) fn problem(&self, link: &SplitLink) -> Option<String> {
        self.invoices().problem(&self.original, link)
    }

    /// The workbook's conditions with the invoices that count.
    pub(crate) fn book(&self) -> &OutputBook {
        &self.book
    }

    /// The numbers of our companies, for adjustments.
    pub(crate) fn companies(&self) -> Vec<String> {
        let companies: BTreeSet<&String> = self
            .book
            .conditions
            .iter()
            .map(|condition| &condition.company)
            .collect();
        companies.into_iter().cloned().collect()
    }

    /// The summary's lines that fit the search.
    pub(crate) fn summary(&self, search: &str) -> Vec<SummaryLine> {
        let mut lines = self.closing.summary();
        lines.retain(|line| fits(search, &[&line.supplier]));
        lines.sort_by_cached_key(|line| {
            (
                line.company.clone(),
                line.kind,
                line.supplier.to_lowercase(),
            )
        });
        lines
    }

    /// What is not as in the last file and fits the search.
    pub(crate) fn changes(&self, search: &str) -> Vec<&AccrualChange> {
        self.changes
            .iter()
            .filter(|change| fits(search, &[&change.key, &change.supplier]))
            .collect()
    }

    /// The positions of a list's lines that fit the search: first those
    /// without an amount, then the largest.
    pub(crate) fn shown(&self, tab: AccrualTab, search: &str) -> Vec<usize> {
        let mut shown: Vec<_> = self
            .closing
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                tab.source() == Some(line.source)
                    && fits(
                        search,
                        &[&line.supplier, &line.condition, &line.description],
                    )
            })
            .map(|(index, line)| (line.open().ifrs.map(|open| open.abs()), index))
            .collect();
        shown.sort_by_key(|&(open, _)| (open.is_some(), Reverse(open)));
        shown.into_iter().map(|(_, index)| index).collect()
    }

    /// How many entries a list has.
    pub(crate) fn count(&self, tab: AccrualTab) -> usize {
        match tab {
            AccrualTab::Summary => self.closing.summary().len(),
            AccrualTab::Changes => self.changes.len(),
            AccrualTab::Sap => self.suggestions().len(),
            AccrualTab::Missing => self.missing.len(),
            AccrualTab::Later => self.later.len(),
            _ => self.shown(tab, "").len(),
        }
    }

    pub(crate) fn line(&self, index: usize) -> Option<&ClosingLine> {
        self.closing.lines.get(index)
    }

    /// What the user decided about a draft or an estimate, or the note of
    /// the closing before without any ticks.
    pub(crate) fn decision(&self, key: &str) -> AccrualDecision {
        self.remembered
            .decisions
            .get(key)
            .cloned()
            .unwrap_or_else(|| AccrualDecision {
                counts: Counts::default(),
                note: self.remembered.notes.get(key).cloned().unwrap_or_default(),
            })
    }

    /// What is accrued in all.
    pub(crate) fn totals(&self) -> Parts {
        let mut totals = Parts::default();
        for line in &self.closing.lines {
            totals += line.parts();
        }
        totals
    }

    /// Everything needed to build the file in the background.
    pub(crate) fn order(&self, accounts: Accounts, day: u32) -> AccrualOrder {
        AccrualOrder {
            closing: self.closing.clone(),
            accounts,
            day,
            cut_off: self.cut_off,
        }
    }
}

fn fits(search: &str, texts: &[&str]) -> bool {
    let search = search.trim().to_lowercase();
    search.is_empty()
        || texts
            .iter()
            .any(|text| text.to_lowercase().contains(&search))
}

/// Reads an amount the user typed; `None` if it is 0 or could mean something
/// else, such as 1.000.
pub(crate) fn typed_amount(text: &str) -> Option<Decimal> {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (whole, cents) = match digits.split_once(['.', ',']) {
        Some((whole, cents)) if matches!(cents.len(), 1 | 2) => (whole, cents),
        Some(_) => return None,
        None => (digits, ""),
    };
    let is_number = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || !is_number(whole) || !is_number(cents) {
        return None;
    }
    let amount: Decimal = format!("{whole}.{cents}0").parse().ok()?;
    let amount = amount.trunc_with_scale(u32::try_from(cents.len()).ok()?);
    (!amount.is_zero()).then_some(if negative { -amount } else { amount })
}
