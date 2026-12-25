//! The file of a closing.

use rust_decimal::Decimal;

use super::{Accounts, Closing, Source, Totals, cents};
use crate::output::{OutputCell, OutputKind, OutputSheet};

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
        rows.push(texts(&[
            "Company", "Account", "Type", "Supplier", "IFRS €", "HGB €",
        ]));
        let mut total = Totals::default();
        for line in &summary {
            total.ifrs += line.ifrs;
            total.hgb += line.hgb;
            rows.push(vec![
                text(&line.company),
                text(accounts.of(line.kind)),
                text(name(line.kind)),
                text(&line.supplier),
                amount(line.ifrs),
                amount(line.hgb),
            ]);
        }
        rows.push(vec![
            text("Total"),
            OutputCell::Empty,
            OutputCell::Empty,
            OutputCell::Empty,
            amount(total.ifrs),
            amount(total.hgb),
        ]);
        OutputSheet {
            name: "Summary".to_owned(),
            rows,
        }
    }

    fn details_sheet(&self, accounts: &Accounts) -> OutputSheet {
        let mut rows = vec![texts(&[
            "Company",
            "Account",
            "Type",
            "Supplier",
            "Condition",
            "Description",
            "Source",
            "Earned IFRS €",
            "Earned HGB €",
            "Invoiced €",
            "Remark",
            "Accrual IFRS €",
            "Accrual HGB €",
        ])];
        let known =
            |value: Option<Decimal>| value.map_or(OutputCell::Empty, |value| amount(cents(value)));
        for line in &self.lines {
            let totals = line.totals();
            if totals == Totals::default() && !line.is_unknown() {
                continue;
            }
            let remark = match (line.is_unknown(), line.note.trim()) {
                (false, note) => note.to_owned(),
                (true, "") => "Not included: cannot be calculated".to_owned(),
                (true, note) => format!("Not included: cannot be calculated. {note}"),
            };
            rows.push(vec![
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
                known(Some(line.invoiced)),
                text(&remark),
                amount(totals.ifrs),
                amount(totals.hgb),
            ]);
        }
        OutputSheet {
            name: "Details".to_owned(),
            rows,
        }
    }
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
