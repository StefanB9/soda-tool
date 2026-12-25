//! The lines of the files.

use rust_decimal::Decimal;

use super::{
    OutputKind,
    item::{Billing, OutputItem, Progress},
    past::{Layout, Reasons},
    read::{OutputBook, OutputCondition},
    shares::{amounts, cents},
};
use crate::{amount::amount_text, error::CoreError, same_amount};

/// The comment on a line that replaces an earlier one.
pub(super) const CANCEL: &str = "Cancel Old";

/// The first number in the price reduction file's first column.
const FIRST: u32 = 10_000;

/// The content of a cell in a new file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum OutputCell {
    /// Nothing.
    #[default]
    Empty,
    /// A number.
    Number(Decimal),
    /// A text.
    Text(String),
    /// A day, counted from 1970-01-01.
    Day(u32),
}

/// A sheet of a new file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputSheet {
    /// Its name.
    pub name: String,
    /// Its rows from the top.
    pub rows: Vec<Vec<OutputCell>>,
}

/// What the service file needs besides the workbook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceCodes {
    /// The order reasons.
    pub reasons: Reasons,
    /// The language of the descriptions.
    pub language: String,
}

fn text(text: &str) -> OutputCell {
    if text.is_empty() {
        OutputCell::Empty
    } else {
        OutputCell::Text(text.to_owned())
    }
}

/// An account or a supplier's number: a number, as in the old files.
fn code(code: &str) -> OutputCell {
    code.parse().map_or_else(|_| text(code), OutputCell::Number)
}

fn number(number: Option<Decimal>) -> OutputCell {
    number.map_or(OutputCell::Empty, |number| {
        OutputCell::Number(number.normalize())
    })
}

fn percent(share: Option<Decimal>) -> Option<Decimal> {
    share.map(|share| share * Decimal::ONE_HUNDRED)
}

/// The items that can go into one of the files.
fn lines<'a>(
    book: &'a OutputBook,
    items: &'a [&OutputItem],
    kind: OutputKind,
) -> impl Iterator<Item = (&'a OutputItem, &'a OutputCondition, &'a Billing)> {
    items.iter().filter_map(move |item| {
        let condition = book.conditions.get(item.condition)?;
        match &item.state {
            Progress::Open(billing) if condition.kind == kind => Some((*item, condition, billing)),
            _ => None,
        }
    })
}

/// An account's part of a price reduction.
struct Part<'a> {
    account: &'a str,
    share: Decimal,
    volume: Option<Decimal>,
    net: Decimal,
}

fn parts<'a>(
    item: &OutputItem,
    condition: &OutputCondition,
    billing: &'a Billing,
) -> Vec<Part<'a>> {
    let shares = &billing.split.shares;
    let volumes = condition
        .base(item.quarter)
        .map_or_else(Vec::new, |base| amounts(shares, base));
    shares
        .iter()
        .zip(amounts(shares, billing.amount))
        .enumerate()
        .map(|(index, (share, net))| Part {
            account: &share.account,
            share: share.share,
            volume: volumes.get(index).copied(),
            net,
        })
        .collect()
}

fn head(layout: &Layout) -> Vec<Vec<OutputCell>> {
    layout
        .head
        .iter()
        .map(|row| row.iter().map(|header| text(header)).collect())
        .collect()
}

/// A line of a layout.
struct Line(Vec<OutputCell>);

impl Line {
    fn new(layout: &Layout) -> Self {
        Self(vec![
            OutputCell::Empty;
            layout.head.first().map_or(0, Vec::len)
        ])
    }

    fn set(&mut self, position: usize, value: OutputCell) {
        if let Some(cell) = self.0.get_mut(position) {
            *cell = value;
        }
    }
}

/// The price reduction file: a line per account.
pub fn price_sheet(
    book: &OutputBook,
    layout: &Layout,
    items: &[&OutputItem],
) -> Result<OutputSheet, CoreError> {
    let scenario = layout.named("Scenario")?;
    let account = layout.named("Sachkonto")?;
    let id = layout.named("Condition ID SAP")?;
    let sap_number = layout.named("SAP No.")?;
    let sap_name = layout.named("SAP Name")?;
    let company = layout.named("Company SAP")?;
    let description = layout.named("Description (on JV)")?;
    let reached = layout.named("reached Level in %")?;
    let fixed = layout.named("reached Level in currency")?;
    let base = layout
        .find(|header| header.starts_with("BASE"))
        .ok_or_else(|| CoreError::NoColumn("BASE".to_owned()))?;
    let share = layout.ending("PV Share")?;
    let volume = layout.ending("PV value")?;
    let net = layout.ending("Cond.Net")?;
    let invoicing = layout.named("Invoicing")?;
    let currency = layout.named("Currency")?;
    let period = layout.named("Period Of Performance")?;
    let comment = layout.comment()?;
    let mut rows = head(layout);
    let mut count = FIRST;
    for (item, condition, billing) in lines(book, items, OutputKind::PriceReduction) {
        for part in parts(item, condition, billing) {
            let mut line = Line::new(layout);
            line.set(scenario, OutputCell::Number(count.into()));
            line.set(account, code(part.account));
            line.set(id, text(&condition.file_id(item.quarter)));
            line.set(sap_number, code(&condition.sap_number));
            line.set(sap_name, text(&condition.sap_name));
            line.set(company, code(&condition.company));
            line.set(description, text(&condition.description));
            line.set(reached, number(percent(condition.percent)));
            line.set(fixed, number(condition.fixed));
            line.set(base, number(condition.base(item.quarter)));
            line.set(share, number(percent(Some(part.share))));
            line.set(volume, number(part.volume));
            line.set(net, number(Some(part.net)));
            line.set(invoicing, text(&condition.invoicing_text));
            line.set(currency, text(&condition.currency));
            line.set(period, text(&billing.period.to_string()));
            if billing.replaces {
                line.set(comment, text(CANCEL));
            }
            rows.push(line.0);
            count += 1;
        }
    }
    Ok(OutputSheet {
        name: layout.sheet.clone(),
        rows,
    })
}

/// The service file: a line per condition, and the sheet that describes them.
pub fn service_sheets(
    book: &OutputBook,
    layout: &Layout,
    codes: &ServiceCodes,
    items: &[&OutputItem],
) -> Result<[OutputSheet; 2], CoreError> {
    let sold_to = layout.named("Sold-to")?;
    let ship_to = layout.named("Ship-to")?;
    let id = layout.named("WKZ-ID")?;
    let reason = layout.named("Order Reason")?;
    let currency = layout.named("Order Currency")?;
    let base = layout.named("WKZ-Basis")?;
    let rate = layout.named("WKZ%")?;
    let amount = layout.named("Amount")?;
    let from = layout.named("Service Period Start")?;
    let until = layout.named("Service Period End")?;
    let comment = layout.comment()?;
    let mut rows = head(layout);
    let mut about = Vec::new();
    for (item, condition, billing) in lines(book, items, OutputKind::Service) {
        let mut line = Line::new(layout);
        let number_in_file = condition.file_id(item.quarter);
        line.set(sold_to, code(&condition.recipient));
        line.set(ship_to, code(&condition.recipient));
        line.set(id, text(&number_in_file));
        line.set(currency, text(&condition.currency));
        // A percentage only where it gives exactly Excel's amount.
        let shown = condition
            .base(item.quarter)
            .zip(condition.percent)
            .filter(|(base, percent)| same_amount(cents(base * percent), billing.amount));
        if let Some((volume, percentage)) = shown {
            line.set(reason, text(&codes.reasons.percent));
            line.set(base, number(Some(volume)));
            line.set(rate, number(percent(Some(percentage))));
        } else {
            line.set(reason, text(&codes.reasons.fixed));
            line.set(amount, number(Some(billing.amount)));
        }
        line.set(from, OutputCell::Day(billing.period.from));
        line.set(until, OutputCell::Day(billing.period.until));
        if billing.replaces {
            line.set(comment, text(CANCEL));
        } else {
            about.push(vec![
                text(&codes.language),
                code(&condition.company),
                code(&condition.recipient),
                text(&number_in_file),
                text(&condition.description),
            ]);
        }
        rows.push(line.0);
    }
    Ok([
        OutputSheet {
            name: layout.sheet.clone(),
            rows,
        },
        OutputSheet {
            name: "description".to_owned(),
            rows: about,
        },
    ])
}

/// The upload sheet's lines without its header: the same as in the price
/// reduction file, with the figures as texts.
pub fn upload_rows(book: &OutputBook, items: &[&OutputItem]) -> Vec<Vec<OutputCell>> {
    let shown = |amount: Option<Decimal>| {
        amount.map_or(OutputCell::Empty, |amount| {
            text(&amount_text(cents(amount)))
        })
    };
    let mut rows = Vec::new();
    for (item, condition, billing) in lines(book, items, OutputKind::PriceReduction) {
        for part in parts(item, condition, billing) {
            rows.push(vec![
                code(part.account),
                text(&condition.file_id(item.quarter)),
                code(&condition.sap_number),
                code(&condition.company),
                text(&condition.description),
                shown(percent(condition.percent)),
                shown(condition.fixed),
                shown(condition.base(item.quarter)),
                text(&format!("{:.4}", part.share * Decimal::ONE_HUNDRED)),
                shown(part.volume),
                shown(Some(part.net)),
                text(&condition.invoicing_text),
                text("Credit Note"),
                text(&condition.currency),
                text(&billing.period.to_string()),
            ]);
        }
    }
    rows
}
