//! A closing: everything that is accrued up to a month, and its file.

mod line;
mod sheets;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rust_decimal::Decimal;

pub use self::line::{ClosingLine, Parts, Source, SummaryLine, Totals};
use super::{
    Accrual, Earned, Month,
    proposals::{Estimate, Proposals},
};
use crate::output::{OutputBook, OutputKind};

/// The standards an amount counts for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// It counts under IFRS.
    pub ifrs: bool,
    /// It counts under HGB.
    pub hgb: bool,
}

/// What the user decided about a draft or an estimate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decision {
    /// Where it counts. Nothing counts without a note.
    pub counts: Counts,
    /// Why.
    pub note: String,
}

/// An amount the user adds or takes off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adjustment {
    /// Its number in the database.
    pub id: i64,
    /// The number of the company.
    pub company: String,
    /// The kind, which decides the account.
    pub kind: OutputKind,
    /// The supplier; may be empty.
    pub supplier: String,
    /// Euros; below 0 to take something off.
    pub amount: Decimal,
    /// Where it counts.
    pub counts: Counts,
    /// Why it is needed.
    pub reason: String,
}

/// What to remember of a written line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptLine {
    /// The line's key.
    pub key: String,
    /// Its supplier.
    pub supplier: String,
    /// What was accrued.
    pub totals: Totals,
}

/// A line that is not what an earlier file said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccrualChange {
    /// The line's key.
    pub key: String,
    /// Its supplier.
    pub supplier: String,
    /// What the earlier file said.
    pub before: Totals,
    /// What it is now.
    pub after: Totals,
}

/// The accounts of the accruals.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Accounts {
    /// For price reductions.
    pub price_reduction: String,
    /// For services.
    pub service: String,
}

impl Accounts {
    /// The account of a kind.
    pub fn of(&self, kind: OutputKind) -> &str {
        match kind {
            OutputKind::PriceReduction => &self.price_reduction,
            OutputKind::Service => &self.service,
        }
    }
}

/// Everything that is or could be accrued up to a month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closing {
    /// The month.
    pub month: Month,
    /// The amounts: conditions, drafts, estimates, adjustments.
    pub lines: Vec<ClosingLine>,
}

/// The start of the keys of suppliers that nothing was bought from.
const NO_PURCHASES: &str = "no-purchases|";

/// The key of the decision that nothing was bought from a supplier. It
/// applies if it counts for IFRS and has a note.
pub fn no_purchases_key(supplier: &str) -> String {
    format!("{NO_PURCHASES}{supplier}")
}

/// The suppliers that nothing was bought from, as the user decided.
pub fn no_purchases(decisions: &BTreeMap<String, Decision>) -> BTreeSet<&str> {
    decisions
        .iter()
        .filter(|(_, decision)| decision.counts.ifrs && !decision.note.trim().is_empty())
        .filter_map(|(key, _)| key.strip_prefix(NO_PURCHASES))
        .collect()
}

/// What a decision lets count: nothing without a note.
fn decided(decisions: &BTreeMap<String, Decision>, key: &str) -> Decision {
    let mut decision = decisions.get(key).cloned().unwrap_or_default();
    if decision.note.trim().is_empty() {
        decision.counts = Counts::default();
    }
    decision
}

/// The lines of an estimate: one for each kind it has a share of.
fn estimated(
    estimate: &Estimate,
    company: &str,
    decision: &Decision,
    month: Month,
) -> Vec<ClosingLine> {
    let line = |kind: Option<OutputKind>, share: Decimal| {
        let amount = Some(estimate.missing * share * month.share_of_year());
        ClosingLine {
            key: estimate.key(),
            source: Source::Estimate,
            company: company.to_owned(),
            kind,
            supplier: estimate.supplier.clone(),
            condition: String::new(),
            description: format!("Estimate, {}", estimate.status),
            earned: Earned {
                ifrs: amount,
                hgb: amount,
            },
            missing: None,
            due: None,
            invoiced: Decimal::ZERO,
            counts: decision.counts,
            note: decision.note.clone(),
        }
    };
    let Some(share) = estimate.reduction else {
        return vec![line(None, Decimal::ONE)];
    };
    [
        (OutputKind::PriceReduction, share),
        (OutputKind::Service, Decimal::ONE - share),
    ]
    .into_iter()
    .filter(|(_, share)| !share.is_zero())
    .map(|(kind, share)| line(Some(kind), share))
    .collect()
}

impl Closing {
    /// Puts the lines together. Conditions count under both standards,
    /// drafts and estimates as the user decided.
    pub fn new(
        book: &OutputBook,
        accruals: &[Accrual],
        proposals: &Proposals,
        decisions: &BTreeMap<String, Decision>,
        adjustments: &[Adjustment],
        month: Month,
    ) -> Self {
        let companies: HashMap<&str, &str> = book
            .conditions
            .iter()
            .map(|condition| (condition.contractor.as_str(), condition.company.as_str()))
            .collect();
        let company = |contractor: &str| {
            let known = companies.get(contractor).copied();
            known.unwrap_or(contractor).to_owned()
        };
        let mut lines = Vec::with_capacity(accruals.len());
        for accrual in accruals {
            let Some(condition) = book.conditions.get(accrual.condition) else {
                continue;
            };
            let (key, source, decision) = if accrual.signed {
                let counts = Counts {
                    ifrs: true,
                    hgb: true,
                };
                let note = String::new();
                let decision = Decision { counts, note };
                (condition.id.clone(), Source::Condition, decision)
            } else {
                let key = format!("draft|{}", condition.id);
                let decision = decided(decisions, &key);
                (key, Source::Draft, decision)
            };
            lines.push(ClosingLine {
                key,
                source,
                company: condition.company.clone(),
                kind: Some(condition.kind),
                supplier: condition.supplier.clone(),
                condition: condition.id.clone(),
                description: condition.description.clone(),
                earned: accrual.earned,
                missing: accrual.missing,
                due: accrual.due.filter(|_| accrual.signed),
                invoiced: accrual.invoiced,
                counts: decision.counts,
                note: decision.note,
            });
        }
        for draft in &proposals.drafts {
            let key = format!("draft|{}", draft.id);
            let decision = decided(decisions, &key);
            let amount = Some(draft.value * month.share_of_year());
            lines.push(ClosingLine {
                key,
                source: Source::Draft,
                company: company(&draft.contractor),
                kind: Some(draft.kind),
                supplier: draft.supplier.clone(),
                condition: draft.id.clone(),
                description: draft.description.clone(),
                earned: Earned {
                    ifrs: amount,
                    hgb: amount,
                },
                missing: None,
                due: None,
                invoiced: Decimal::ZERO,
                counts: decision.counts,
                note: decision.note,
            });
        }
        for estimate in &proposals.estimates {
            let decision = decided(decisions, &estimate.key());
            let company = company(&estimate.contractor);
            lines.extend(estimated(estimate, &company, &decision, month));
        }
        for adjustment in adjustments {
            let amount = Some(adjustment.amount);
            lines.push(ClosingLine {
                key: format!("adjustment|{}", adjustment.id),
                source: Source::Adjustment,
                company: adjustment.company.clone(),
                kind: Some(adjustment.kind),
                supplier: adjustment.supplier.clone(),
                condition: String::new(),
                description: "Adjustment".to_owned(),
                earned: Earned {
                    ifrs: amount,
                    hgb: amount,
                },
                missing: None,
                due: None,
                invoiced: Decimal::ZERO,
                counts: adjustment.counts,
                note: adjustment.reason.clone(),
            });
        }
        Self { month, lines }
    }

    /// How many lines should count, but have no amount or kind.
    pub fn unknown(&self) -> usize {
        self.lines.iter().filter(|line| line.is_unknown()).count()
    }

    /// What is accrued by company, kind and supplier.
    pub fn summary(&self) -> Vec<SummaryLine> {
        let mut sums: BTreeMap<(&str, OutputKind, &str), Parts> = BTreeMap::new();
        for line in &self.lines {
            let (Some(kind), parts) = (line.kind, line.parts()) else {
                continue;
            };
            if parts != Parts::default() {
                *sums
                    .entry((&line.company, kind, &line.supplier))
                    .or_default() += parts;
            }
        }
        sums.into_iter()
            .map(|((company, kind, supplier), parts)| SummaryLine {
                company: company.to_owned(),
                kind,
                supplier: supplier.to_owned(),
                parts,
            })
            .collect()
    }

    /// What to remember once the file is written: everything accrued, by key.
    pub fn kept(&self) -> Vec<KeptLine> {
        let mut kept: BTreeMap<&str, (&str, Totals)> = BTreeMap::new();
        for line in &self.lines {
            let totals = line.totals();
            if totals != Totals::default() {
                let (_, sum) = kept
                    .entry(&line.key)
                    .or_insert((&line.supplier, Totals::default()));
                *sum += totals;
            }
        }
        kept.into_iter()
            .map(|(key, (supplier, totals))| KeptLine {
                key: key.to_owned(),
                supplier: supplier.to_owned(),
                totals,
            })
            .collect()
    }

    /// What is not as in an earlier file, by key.
    pub fn changes(&self, earlier: &[KeptLine]) -> Vec<AccrualChange> {
        let mut both: BTreeMap<String, (String, Totals, Totals)> = BTreeMap::new();
        for line in earlier {
            both.entry(line.key.clone())
                .or_insert_with(|| (line.supplier.clone(), Totals::default(), Totals::default()))
                .1 = line.totals;
        }
        for line in self.kept() {
            both.entry(line.key)
                .or_insert_with(|| (line.supplier, Totals::default(), Totals::default()))
                .2 = line.totals;
        }
        both.into_iter()
            .filter(|(_, (_, before, after))| before != after)
            .map(|(key, (supplier, before, after))| AccrualChange {
                key,
                supplier,
                before,
                after,
            })
            .collect()
    }
}
