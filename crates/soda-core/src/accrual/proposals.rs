//! What could be accrued besides the signed conditions.

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use rust_decimal::Decimal;

use crate::{
    check::{head_row, is_condition, number},
    error::CoreError,
    headers::Headers,
    layout::{Grid, text},
    output::OutputKind,
};

/// A condition that is not signed and not considered in the workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// Its number.
    pub id: String,
    /// Its supplier.
    pub supplier: String,
    /// Our company it is with.
    pub contractor: String,
    /// Its description.
    pub description: String,
    /// Its kind.
    pub kind: OutputKind,
    /// Its value for the year in euros.
    pub value: Decimal,
}

/// What a supplier is expected to give for the year besides the recorded
/// conditions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Estimate {
    /// The supplier.
    pub supplier: String,
    /// Our company it is with.
    pub contractor: String,
    /// How far the agreement is.
    pub status: String,
    /// The expected value less the recorded conditions, in euros a year;
    /// below 0 if more is recorded than expected.
    pub missing: Decimal,
    /// The share of price reductions in the recorded conditions. Without any,
    /// it is all of what our company has more of; `None` if it has nothing.
    pub reduction: Option<Decimal>,
}

impl Estimate {
    /// What identifies it, for decisions and comparisons.
    pub fn key(&self) -> String {
        format!("estimate|{}|{}", self.supplier, self.contractor)
    }
}

/// What the user can add to the signed conditions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Proposals {
    /// Conditions that are not signed.
    pub drafts: Vec<Draft>,
    /// Suppliers' estimates.
    pub estimates: Vec<Estimate>,
}

/// The sheets with proposals.
#[derive(Debug, Clone, Copy)]
pub struct ProposalSheets<'a, G> {
    /// One line per condition.
    pub conditions: &'a G,
    /// One line per supplier with the expected value.
    pub estimates: &'a G,
}

impl Proposals {
    /// Reads every proposal that is worth a cent or more.
    pub fn read<G: Grid>(sheets: &ProposalSheets<'_, G>) -> Result<Self, CoreError> {
        let (drafts, shares) = conditions(sheets.conditions)?;
        Ok(Self {
            drafts,
            estimates: estimates(sheets.estimates, &shares)?,
        })
    }
}

fn is_nothing(amount: Decimal) -> bool {
    amount.abs() < Decimal::new(1, 2)
}

/// The recorded values of a supplier's conditions with one of our companies:
/// price reductions, and all.
type Recorded = HashMap<(String, String), (Decimal, Decimal)>;

fn conditions(grid: &impl Grid) -> Result<(Vec<Draft>, Recorded), CoreError> {
    let head = head_row(grid)?;
    let headers = Headers::read(grid, head);
    let id = headers.named("Condition ID")?;
    let supplier = headers.named("Supplier (manual)")?;
    let contractor = headers.named("Contractor")?;
    let description = headers.named("Description (on JV)")?;
    let kind = headers.named("Considered as…")?;
    let agreement = headers.named("status of agreement (categorisation)")?;
    let value = headers.named("value YE est. (€)")?;
    let mut drafts = Vec::new();
    let mut recorded = Recorded::new();
    for row in head + 1..=grid.size().0 {
        let text = |column| text(grid, row, column);
        let agreement = text(agreement);
        if !is_condition(&text(id), &text(supplier))
            || matches!(agreement.as_str(), "old" | "improbable")
        {
            continue;
        }
        let kind = if text(kind) == "Service" {
            OutputKind::Service
        } else {
            OutputKind::PriceReduction
        };
        let value = number(&grid.content(row, value).value).unwrap_or_default();
        let sum = recorded
            .entry((text(supplier), text(contractor)))
            .or_default();
        if kind == OutputKind::PriceReduction {
            sum.0 += value;
        }
        sum.1 += value;
        if agreement == "probable" && !is_nothing(value) {
            drafts.push(Draft {
                id: text(id),
                supplier: text(supplier),
                contractor: text(contractor),
                description: text(description),
                kind,
                value,
            });
        }
    }
    Ok((drafts, recorded))
}

/// All or nothing: whether most of our company's value is price reductions.
fn usual_share(recorded: &Recorded, contractor: &str) -> Option<Decimal> {
    let (reductions, all) = recorded
        .iter()
        .filter(|((_, own), _)| own == contractor)
        .fold((Decimal::ZERO, Decimal::ZERO), |sum, (_, (part, all))| {
            (sum.0 + part, sum.1 + all)
        });
    let share = reductions.checked_div(all)?;
    Some(if share * Decimal::TWO > Decimal::ONE {
        Decimal::ONE
    } else {
        Decimal::ZERO
    })
}

fn estimates(grid: &impl Grid, recorded: &Recorded) -> Result<Vec<Estimate>, CoreError> {
    let headers = Headers::read(grid, 1);
    let supplier = headers.named("Supplier (manual)")?;
    let contractor = headers.named("Contractor")?;
    let status = headers.named("Status SAT")?;
    let missing = headers.named("Delta Actual")?;
    Ok((2..=grid.size().0)
        .filter_map(|row| {
            let text = |column| text(grid, row, column);
            let missing = number(&grid.content(row, missing).value)?;
            let key = (text(supplier), text(contractor));
            if key.0.is_empty() || key.1.is_empty() || is_nothing(missing) {
                return None;
            }
            let share = recorded
                .get(&key)
                .and_then(|(reductions, all)| reductions.checked_div(*all))
                .or_else(|| usual_share(recorded, &key.1));
            let (supplier, contractor) = key;
            Some(Estimate {
                supplier,
                contractor,
                status: text(status),
                missing,
                reduction: share,
            })
        })
        .collect())
}
