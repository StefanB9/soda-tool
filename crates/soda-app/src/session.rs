//! One review: the state of every row, without any window.

mod line;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use soda_core::{
    AutoshipRow, Decision, Evidence, MatchKey, NameMatch, NewFigure, PriceBasis, Quarter,
    QueryResult, Rates, RowKey, Rule, Suggestion, counted_twice, propose, propose_none, suggest,
};

pub(crate) use self::line::{Line, State, Tab, change, is_large};

/// A review of one quarter.
#[derive(Debug, Clone)]
pub(crate) struct Session {
    rows: Vec<AutoshipRow>,
    rates: Rates,
    query: QueryResult,
    quarter: Quarter,
    /// What the user confirmed, by row.
    decisions: Vec<Option<Decision>>,
    suggestions: Vec<Option<Suggested>>,
    /// The ticks the user set or removed.
    ticks: Vec<Option<bool>>,
    lines: Vec<Line>,
}

/// What the app would decide.
#[derive(Debug, Clone)]
struct Suggested {
    decision: Decision,
    /// The workbook's figures fit, not only the name.
    supported: bool,
}

impl Session {
    /// A review of `quarter`. Looks through the whole query for suggestions,
    /// so it belongs in the background.
    pub(crate) fn new(
        rows: Vec<AutoshipRow>,
        rates: Rates,
        query: QueryResult,
        saved: &BTreeMap<RowKey, Decision>,
        quarter: Quarter,
    ) -> Self {
        let decisions = rows
            .iter()
            .map(|row| saved.get(&row.key).cloned())
            .collect();
        let mut session = Self {
            suggestions: suggestions(&rows, &query, quarter.year()),
            ticks: vec![None; rows.len()],
            lines: Vec::new(),
            decisions,
            rows,
            rates,
            query,
            quarter,
        };
        session.refresh();
        session
    }

    /// The rows, in the workbook's order.
    pub(crate) fn rows(&self) -> &[AutoshipRow] {
        &self.rows
    }

    /// The state of each row, in the same order.
    pub(crate) fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// The query's totals.
    pub(crate) fn query(&self) -> &QueryResult {
        &self.query
    }

    /// The quarter being filled.
    pub(crate) fn quarter(&self) -> Quarter {
        self.quarter
    }

    /// Changes to another quarter; ticks start afresh.
    pub(crate) fn set_quarter(&mut self, quarter: Quarter) {
        self.quarter = quarter;
        self.ticks.fill(None);
        self.refresh();
    }

    /// The rows of a tab whose supplier, description or rule contains
    /// `search`, by position.
    pub(crate) fn shown(&self, tab: Tab, search: &str) -> Vec<usize> {
        let search = search.trim().to_lowercase();
        let contains = |text: &str| text.to_lowercase().contains(&search);
        self.rows
            .iter()
            .zip(&self.lines)
            .enumerate()
            .filter(|(_, (row, line))| {
                line.is_in(tab)
                    && (contains(&row.supplier)
                        || contains(&row.key.description)
                        || line
                            .decision
                            .as_ref()
                            .is_some_and(|decision| contains(&rule_text(decision))))
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Decides for a row and returns what to save.
    pub(crate) fn decide(&mut self, index: usize, decision: Decision) -> Option<RowKey> {
        let key = self.rows.get(index)?.key.clone();
        *self.decisions.get_mut(index)? = Some(decision);
        self.refresh();
        Some(key)
    }

    /// Confirms every suggestion that the workbook's figures support, and
    /// returns what to save.
    pub(crate) fn confirm_supported(&mut self) -> Vec<(RowKey, Decision)> {
        let mut confirmed = Vec::new();
        for ((row, decision), suggested) in self
            .rows
            .iter()
            .zip(&mut self.decisions)
            .zip(&self.suggestions)
        {
            if let (None, Some(suggested)) = (&decision, suggested)
                && suggested.supported
            {
                *decision = Some(suggested.decision.clone());
                confirmed.push((row.key.clone(), suggested.decision.clone()));
            }
        }
        self.refresh();
        confirmed
    }

    /// How many suggestions [`Self::confirm_supported`] would confirm.
    pub(crate) fn supported(&self) -> usize {
        self.decisions
            .iter()
            .zip(&self.suggestions)
            .filter(|(decision, suggested)| {
                decision.is_none() && suggested.as_ref().is_some_and(|s| s.supported)
            })
            .count()
    }

    /// Ticks or unticks a row, if it has a figure to write.
    pub(crate) fn tick(&mut self, index: usize, ticked: bool) {
        if let Some(line) = self.lines.get_mut(index)
            && line.new_figure().is_some()
            && let Some(tick) = self.ticks.get_mut(index)
        {
            line.ticked = ticked;
            *tick = Some(ticked);
        }
    }

    /// The figures to write, by row number.
    pub(crate) fn figures(&self) -> Vec<(u32, NewFigure)> {
        self.rows
            .iter()
            .zip(&self.lines)
            .filter(|(_, line)| line.ticked)
            .filter_map(|(row, line)| Some((row.row, line.new_figure()?.clone())))
            .collect()
    }

    /// Months without a rate that ticked rows need.
    pub(crate) fn missing_rates(&self) -> Vec<u8> {
        let months: BTreeSet<u8> = self
            .lines
            .iter()
            .filter(|line| line.ticked)
            .filter_map(|line| line.proposal.as_ref())
            .flat_map(|proposal| proposal.missing_rates.iter().copied())
            .collect();
        months.into_iter().collect()
    }

    /// Works out every line again: one decision can change others, because
    /// two rows may take the same sales.
    fn refresh(&mut self) {
        let confirmed: Vec<_> = self
            .rows
            .iter()
            .zip(&self.decisions)
            .map(|(row, decision)| (row, decision.as_ref().and_then(rule)))
            .collect();
        let twice = counted_twice(&confirmed, &self.query);
        self.lines = (0..)
            .zip(&self.rows)
            .zip(&self.decisions)
            .zip(&self.suggestions)
            .zip(&self.ticks)
            .map(|((((index, row), decision), suggested), tick)| {
                let shown = decision
                    .as_ref()
                    .or_else(|| suggested.as_ref().map(|suggested| &suggested.decision));
                let proposal = match shown {
                    Some(decision) => rule(decision)
                        .map(|rule| propose(row, rule, &self.query, &self.rates, self.quarter)),
                    None => propose_none(row, &self.query, self.quarter),
                };
                Line::new(
                    shown.cloned(),
                    decision.is_some(),
                    twice.contains(&index),
                    proposal,
                    *tick,
                )
            })
            .collect();
    }
}

/// The best suggestion for each row.
fn suggestions(rows: &[AutoshipRow], query: &QueryResult, year: u16) -> Vec<Option<Suggested>> {
    let best: Vec<Option<Suggestion>> = rows
        .iter()
        .map(|row| suggest(row, query, year).into_iter().next())
        .collect();
    let rules: Vec<_> = rows
        .iter()
        .zip(&best)
        .map(|(row, best)| (row, best.as_ref().map(|best| &best.rule)))
        .collect();
    let twice = counted_twice(&rules, query);
    let has_figures = |row: &AutoshipRow| {
        row.figures
            .iter()
            .any(|figure| figure.amount().is_some_and(|amount| !amount.is_zero()))
    };
    // An unused row next to one that takes its supplier's sales, such as the
    // USD row of a supplier paid in EUR.
    let taken: Vec<_> = twice
        .iter()
        .filter_map(|&index| rules.get(index).copied())
        .filter(|(row, _)| has_figures(row))
        .collect();
    rows.iter()
        .zip(&best)
        .map(|(row, best)| {
            let best = best.as_ref()?;
            let Evidence { exact, close, name } = best.evidence;
            let mut with_taken = taken.clone();
            with_taken.push((row, Some(&best.rule)));
            let unused =
                !has_figures(row) && counted_twice(&with_taken, query).contains(&taken.len());
            Some(if unused {
                Suggested {
                    decision: Decision::Skip,
                    supported: false,
                }
            } else {
                Suggested {
                    decision: Decision::Use(best.rule.clone()),
                    supported: exact > 0 || (close > 0 && name >= NameMatch::Similar),
                }
            })
        })
        .collect()
}

fn rule(decision: &Decision) -> Option<&Rule> {
    match decision {
        Decision::Use(rule) => Some(rule),
        Decision::Skip => None,
    }
}

/// A decision in words, the name first: a narrow column cuts off the end.
pub(crate) fn rule_text(decision: &Decision) -> String {
    let Decision::Use(Rule { key, basis }) = decision else {
        return "Don't fill".to_owned();
    };
    let basis = basis_text(*basis);
    match key {
        MatchKey::Manufacturer(name) => format!("{name} · manufacturer · {basis}"),
        MatchKey::Supplier(name) => format!("{name} · supplier · {basis}"),
        MatchKey::Both {
            manufacturer,
            supplier,
        } => format!("{manufacturer} from {supplier} · {basis}"),
    }
}

/// A rule's key in words.
pub(crate) fn key_text(key: &MatchKey) -> String {
    match key {
        MatchKey::Manufacturer(name) => format!("Manufacturer {name}"),
        MatchKey::Supplier(name) => format!("Supplier {name}"),
        MatchKey::Both {
            manufacturer,
            supplier,
        } => format!("Manufacturer {manufacturer} from supplier {supplier}"),
    }
}

/// A price basis in words.
pub(crate) fn basis_text(basis: PriceBasis) -> &'static str {
    match basis {
        PriceBasis::Sales => "Sales",
        PriceBasis::List => "List",
        PriceBasis::Net1 => "Net 1",
    }
}
