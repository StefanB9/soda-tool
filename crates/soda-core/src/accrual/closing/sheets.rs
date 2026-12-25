//! The file of a closing.

use rust_decimal::Decimal;

use super::{Accounts, Closing, ClosingLine, Parts, Source, Totals};
use crate::output::{OutputCell, OutputKind, OutputSheet, cents};

/// The headers of the amounts.
const AMOUNTS: [&str; 6] = [
    "To be invoiced IFRS €",
    "To be invoiced HGB €",
    "Accrual IFRS €",
    "Accrual HGB €",
    "Total IFRS €",
    "Total HGB €",
];

fn amounts(parts: &Parts) -> impl Iterator<Item = OutputCell> {
    [parts.to_invoice, parts.accrual, parts.total()]
        .into_iter()
        .flat_map(|totals| [amount(totals.ifrs), amount(totals.hgb)])
}

impl Closing {
    /// The sheets of the file: a summary, and every line that counts.
    pub fn sheets(&self, accounts: &Accounts) -> [OutputSheet; 2] {
        [self.summary_sheet(accounts), self.details_sheet(accounts)]
    }

    fn summary_sheet(&self, accounts: &Accounts) -> OutputSheet {
        let summary = self.summary();
        let mut rows = Vec::with_capacity(summary.len() + 3);
        let month = format!("{:02}/{}", self.month.number(), self.month.year());
        rows.push(vec![text("Accruals up to"), text(&month)]);
        let mut head = texts(&["Company", "Account", "Type", "Supplier"]);
        head.extend(texts(&AMOUNTS));
        rows.push(head);
        let mut total = Parts::default();
        for line in &summary {
            total += line.parts;
            let mut row = vec![
                text(&line.company),
                text(accounts.of(line.kind)),
                text(name(line.kind)),
                text(&line.supplier),
            ];
            row.extend(amounts(&line.parts));
            rows.push(row);
        }
        let mut last = vec![
            text("Total"),
            OutputCell::Empty,
            OutputCell::Empty,
            OutputCell::Empty,
        ];
        last.extend(amounts(&total));
        rows.push(last);
        OutputSheet {
            name: "Summary".to_owned(),
            rows,
        }
    }

    fn details_sheet(&self, accounts: &Accounts) -> OutputSheet {
        let mut head = texts(&[
            "Company",
            "Account",
            "Type",
            "Supplier",
            "Condition",
            "Description",
            "Source",
            "Earned IFRS €",
            "Earned HGB €",
            "Due €",
            "Invoiced €",
            "Remark",
        ]);
        head.extend(texts(&AMOUNTS));
        let mut rows = vec![head];
        let known =
            |value: Option<Decimal>| value.map_or(OutputCell::Empty, |value| amount(cents(value)));
        for line in &self.lines {
            let parts = line.parts();
            if line.totals() == Totals::default() && !line.is_unknown() {
                continue;
            }
            let remark = remark(line);
            let mut row = vec![
                text(&line.company),
                text(line.kind.map_or("", |kind| accounts.of(kind))),
                text(line.kind.map_or("", name)),
                text(&line.supplier),
                text(&line.condition),
                text(&line.description),
                text(match line.source {
                    Source::Condition => "Condition",
                    Source::Draft => "Not signed",
                    Source::Estimate => "Estimate",
                    Source::Adjustment => "Adjustment",
                }),
                known(line.earned.ifrs),
                known(line.earned.hgb),
                known(line.due),
                known(Some(line.invoiced)),
                text(&remark),
            ];
            row.extend(amounts(&parts));
            rows.push(row);
        }
        OutputSheet {
            name: "Details".to_owned(),
            rows,
        }
    }
}

/// What a reader of the file should know about a line.
fn remark(line: &ClosingLine) -> String {
    let mut remarks = Vec::new();
    if line.is_unknown() {
        remarks.push("Not included: cannot be calculated".to_owned());
    }
    if let Some(missing) = line.missing {
        let (number, year) = (missing.since.number(), missing.since.year());
        remarks.push(if missing.estimated {
            format!("Purchases missing since Q{number} {year}, partly estimated")
        } else {
            format!("No purchases since Q{number} {year}")
        });
    }
    if !line.note.trim().is_empty() {
        remarks.push(line.note.trim().to_owned());
    }
    remarks.join(". ")
}

fn name(kind: OutputKind) -> &'static str {
    match kind {
        OutputKind::PriceReduction => "Purchase Price Reduction",
        OutputKind::Service => "Service",
    }
}

fn amount(amount: Decimal) -> OutputCell {
    OutputCell::Number(amount)
}

fn text(text: &str) -> OutputCell {
    if text.is_empty() {
        OutputCell::Empty
    } else {
        OutputCell::Text(text.to_owned())
    }
}

fn texts(texts: &[&str]) -> Vec<OutputCell> {
    texts.iter().copied().map(text).collect()
}
