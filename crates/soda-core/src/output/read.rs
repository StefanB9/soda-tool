//! Reads what the files need from the workbook.

use rust_decimal::Decimal;

use super::{
    OutputKind,
    history::{Before, Billed},
    item::{OutputItem, Progress},
    period::Period,
    shares::{Share, cents},
};
use crate::{
    calculate::Invoicing,
    check::{head_row, header, is_active, is_condition, number},
    error::CoreError,
    headers::Headers,
    layout::{Grid, Value, text},
    quarter::Quarter,
};

/// The sheets the outputs need.
#[derive(Debug, Clone, Copy)]
pub struct OutputSheets<'a, G> {
    /// One line per condition.
    pub conditions: &'a G,
    /// The upload sheet, which gets new lines.
    pub upload: &'a G,
    /// The quarter the workbook is set to.
    pub quarter: Quarter,
}

/// What the files need from a workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputBook {
    /// The quarter the workbook is set to; its splits are for this one.
    pub quarter: Quarter,
    /// Every condition that counts.
    pub conditions: Vec<OutputCondition>,
    /// The last row in use on the upload sheet.
    pub upload_rows: u32,
}

/// A condition as the workbook shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputCondition {
    /// Its number.
    pub id: String,
    /// The supplier's name.
    pub supplier: String,
    /// The company it is agreed with.
    pub contractor: String,
    /// That company's number.
    pub company: String,
    /// The supplier's number in SAP.
    pub sap_number: String,
    /// The number of who gets the invoice.
    pub recipient: String,
    /// The supplier's name in SAP.
    pub sap_name: String,
    /// The text for the supplier.
    pub description: String,
    /// The file it belongs to.
    pub kind: OutputKind,
    /// Its currency.
    pub currency: String,
    /// When it is invoiced; `None` if the workbook's word is not known.
    pub invoicing: Option<Invoicing>,
    /// The word for it in the workbook.
    pub invoicing_text: String,
    /// The period the workbook shows.
    pub period: Option<Period>,
    /// True if it is invoiced outside the files.
    pub manual: bool,
    /// The percentage reached, such as 0.02.
    pub percent: Option<Decimal>,
    /// The fixed amount reached.
    pub fixed: Option<Decimal>,
    /// The year's base.
    year_base: Option<Decimal>,
    /// The purchase volume of each quarter.
    volumes: [Option<Decimal>; 4],
    /// What is to be invoiced after each quarter; `None` for an error.
    pub due: [Option<Decimal>; 4],
    /// What SAP shows as invoiced for each quarter.
    pub invoiced: [Decimal; 4],
    /// How the workbook spreads it over accounts.
    pub shares: Vec<Share>,
}

impl OutputCondition {
    /// The volume behind the amount of a quarter.
    pub fn base(&self, quarter: Quarter) -> Option<Decimal> {
        let [first, second, third, fourth] = self.volumes;
        match (self.invoicing?, quarter.number()) {
            (Invoicing::Quarterly, 1) => first,
            (Invoicing::Quarterly, 2) => second,
            (Invoicing::Quarterly, 3) => third,
            (Invoicing::Quarterly, _) => fourth,
            (Invoicing::BiAnnually, 1 | 2) => Some(first? + second?),
            (Invoicing::BiAnnually, _) => Some(third? + fourth?),
            (Invoicing::Annually | Invoicing::OneOff(_), _) => self.year_base,
        }
    }

    /// The number the files use for a quarter.
    pub fn file_id(&self, quarter: Quarter) -> String {
        let (year, number) = (quarter.year() % 100, quarter.number());
        format!("{}/{year:02}Q{number}", self.id)
    }
}

/// A value for a quarter.
pub(super) fn of_quarter<T: Copy>(values: &[T; 4], quarter: Quarter) -> Option<T> {
    values.get(usize::from(quarter.number()) - 1).copied()
}

impl OutputBook {
    /// Reads every condition that counts.
    pub fn read<G: Grid>(sheets: &OutputSheets<'_, G>) -> Result<Self, CoreError> {
        let upload = sheets.upload;
        if text(upload, 1, 1) != "Sachkonto" || text(upload, 1, 2) != "Condition ID SAP" {
            return Err(CoreError::MissingHeader(
                "row with \"Sachkonto\" and \"Condition ID SAP\"",
            ));
        }
        Ok(Self {
            quarter: sheets.quarter,
            conditions: conditions(sheets.conditions)?,
            upload_rows: upload.size().0,
        })
    }

    /// What to remember of an item that is written to a file.
    pub fn billed(&self, item: &OutputItem) -> Option<Billed> {
        let Progress::Open(billing) = &item.state else {
            return None;
        };
        let condition = self.conditions.get(item.condition)?;
        Some(Billed {
            condition: condition.id.clone(),
            quarter: item.quarter,
            amount: billing.amount,
            replaces: billing.replaces,
            before: Some(Before {
                invoiced: item.invoiced.unwrap_or_default(),
                sap: of_quarter(&condition.invoiced, item.quarter)?,
            }),
            shares: billing.split.shares.clone(),
        })
    }
}

/// The columns with an account's share, and the accounts.
fn accounts(grid: &impl Grid, head: u32) -> Vec<(u32, String)> {
    (1..=grid.size().1)
        .filter(|&column| header(grid, head, column).ends_with("PV Share"))
        .filter_map(|column| {
            let account = text(grid, 1, column);
            let is_number = !account.is_empty() && account.bytes().all(|b| b.is_ascii_digit());
            is_number.then_some((column, account))
        })
        .collect()
}

fn conditions(grid: &impl Grid) -> Result<Vec<OutputCondition>, CoreError> {
    let head = head_row(grid)?;
    let headers = Headers::read(grid, head);
    let named = |name: &str| headers.named(name);
    let quarters = |start: &str, end: &str| -> Result<[u32; 4], CoreError> {
        Ok([
            named(&format!("{start}1{end}"))?,
            named(&format!("{start}2{end}"))?,
            named(&format!("{start}3{end}"))?,
            named(&format!("{start}4{end}"))?,
        ])
    };
    let id = named("Condition ID")?;
    let supplier = named("Supplier (manual)")?;
    let contractor = named("Contractor")?;
    let company = named("Company SAP")?;
    let sap_number = named("SAP No.")?;
    let recipient = named("Different Invoice Recipient")?;
    let sap_name = named("Creditor name (SAP)")?;
    let description = named("Description (on JV)")?;
    let kind = named("Considered as…")?;
    let currency = named("Currency (manual)")?;
    let invoicing = named("Invoicing")?;
    let date = named("Condition date (one-off)")?;
    let period = named("period of performance")?;
    let manual = named("Manual Invoicing")?;
    let agreement = named("status of agreement (categorisation)")?;
    let excluded = named("Condition to be not considered")?;
    let percent = named("reached Level in %")?;
    let fixed = named("reached Level in currency")?;
    let year_base = headers.latest("Base")?;
    let volumes = quarters("PV Q", " (curr.)")?;
    let due = quarters("To be invoiced Q", " (curr.)")?;
    let invoiced = quarters("Actually invoiced (curr.) Q", "")?;
    let accounts = accounts(grid, head);
    if accounts.is_empty() {
        return Err(CoreError::NoColumn("PV Share".to_owned()));
    }
    let read = |row| {
        let text = |column| text(grid, row, column);
        let value = |column| grid.content(row, column).value;
        let amount = |column| number(&value(column));
        // An empty cell is nothing; an error is not known.
        let known = |column| match value(column) {
            Value::Empty => Some(Decimal::ZERO),
            other => number(&other),
        };
        let kind = if text(kind) == "Service" {
            OutputKind::Service
        } else {
            OutputKind::PriceReduction
        };
        let own_number = text(sap_number);
        let other_number = text(recipient);
        OutputCondition {
            id: text(id),
            supplier: text(supplier),
            contractor: text(contractor),
            company: text(company),
            recipient: if other_number.is_empty() {
                own_number.clone()
            } else {
                other_number
            },
            sap_number: own_number,
            sap_name: text(sap_name).trim_start_matches('#').to_owned(),
            description: text(description),
            kind,
            currency: text(currency),
            invoicing: Invoicing::read(&text(invoicing), amount(date)),
            invoicing_text: text(invoicing),
            // A number has lost its leading zero.
            period: Period::parse(&format!("{:0>16}", text(period))),
            manual: !text(manual).is_empty(),
            percent: amount(percent),
            fixed: amount(fixed),
            year_base: amount(year_base),
            volumes: volumes.map(known),
            due: due.map(known),
            invoiced: invoiced.map(|column| cents(amount(column).unwrap_or_default())),
            shares: accounts
                .iter()
                .filter_map(|(column, account)| {
                    Some(Share {
                        account: account.clone(),
                        share: amount(*column)?,
                    })
                })
                .collect(),
        }
    };
    Ok((head + 1..=grid.size().0)
        .filter(|&row| {
            is_condition(&text(grid, row, id), &text(grid, row, supplier))
                && !text(grid, row, id).is_empty()
                && is_active(&text(grid, row, agreement), &text(grid, row, excluded))
        })
        .map(read)
        .collect())
}
