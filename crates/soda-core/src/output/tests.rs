//! Tests of the outputs.

mod amounts;
mod files;
mod items;
mod past;

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use rust_decimal::Decimal;

use super::{Billed, OutputBook, OutputItem, OutputSheets, items};
use crate::{Quarter, layout::test_support::Cells};

pub(super) fn quarter(number: u8) -> Result<Quarter> {
    Quarter::new(2026, number).context("a valid quarter")
}

/// The headers of a conditions sheet with two accounts, 7 and 8.
const ACCOUNTS: usize = 30;
pub(super) const HEAD: [&str; 34] = [
    "Condition ID",
    "Supplier (manual)",
    "Contractor",
    "SAP No.",
    "Different Invoice Recipient",
    "Manual Invoicing",
    "Creditor name (SAP)",
    "Company SAP",
    "Currency (manual)",
    "Description (on JV)",
    "period of performance",
    "Invoicing",
    "Considered as…",
    "status of agreement (categorisation)",
    "Condition to be not considered",
    "PV Q1 (curr.)",
    "PV Q2 (curr.)",
    "PV Q3 (curr.)",
    "PV Q4 (curr.)",
    "Base 2026",
    "Condition date (one-off)",
    "reached Level in %",
    "reached Level in currency",
    "To be invoiced Q1 (curr.)",
    "To be invoiced Q2 (curr.)",
    "To be invoiced Q3 (curr.)",
    "To be invoiced Q4 (curr.)",
    "Actually invoiced (curr.) Q1",
    "Actually invoiced (curr.) Q2",
    "Actually invoiced (curr.) Q3",
    "DE Imports PV Share",
    "DE Imports Cond.Net",
    "DE Local PV Share",
    "Actually invoiced (curr.) Q4",
];

/// A condition's line: 2% on 1000 in Q3, spread 40 to 60, with some cells
/// changed.
pub(super) fn line(changes: &[(&'static str, &'static str)]) -> Vec<&'static str> {
    HEAD.iter()
        .enumerate()
        .map(|(column, header)| {
            if let Some((_, text)) = changes.iter().find(|(changed, _)| changed == header) {
                return *text;
            }
            match *header {
                "Condition ID" => "W-1",
                "Supplier (manual)" => "Acme",
                "Contractor" => "Shop AG",
                "SAP No." => "77",
                "Creditor name (SAP)" => "#Acme Ltd.",
                "Company SAP" => "10",
                "Currency (manual)" => "EUR",
                "Description (on JV)" => "Bonus",
                "period of performance" => "0107202630092026",
                "Invoicing" => "quarterly",
                "Considered as…" => "Purchase Price Reduction",
                "status of agreement (categorisation)" => "certain",
                "PV Q1 (curr.)" => "500",
                "PV Q3 (curr.)" => "1000",
                "Base 2026" => "4000",
                "reached Level in %" => "0.02",
                "To be invoiced Q3 (curr.)" => "20",
                "DE Imports PV Share" => "0.4",
                "DE Local PV Share" => "0.6",
                _ if column >= ACCOUNTS => "",
                header if header.contains("invoiced") => "0",
                _ => "",
            }
        })
        .collect()
}

/// A workbook set to Q3 2026.
pub(super) fn book(lines: &[Vec<&'static str>]) -> Result<OutputBook> {
    let mut accounts = [""; HEAD.len()];
    accounts[ACCOUNTS] = "7";
    accounts[ACCOUNTS + 2] = "8";
    let mut rows: Vec<&[&str]> = vec![&accounts, &HEAD];
    rows.extend(lines.iter().map(Vec::as_slice));
    let conditions = Cells::new(1, &rows);
    let upload = Cells::new(1, &[&["Sachkonto", "Condition ID SAP"], &["1"], &["2"]]);
    Ok(OutputBook::read(&OutputSheets {
        conditions: &conditions,
        upload: &upload,
        quarter: quarter(3)?,
    })?)
}

/// What a workbook with these lines has open up to Q3.
pub(super) fn open(lines: &[Vec<&'static str>], billed: &[Billed]) -> Result<Vec<OutputItem>> {
    let book = book(lines)?;
    Ok(items(&book, quarter(3)?, &files(billed), &BTreeSet::new()))
}

/// Each line in a file of its own.
pub(super) fn files(billed: &[Billed]) -> Vec<Vec<Billed>> {
    billed.iter().map(|line| vec![line.clone()]).collect()
}

pub(super) fn cents(cents: i64) -> Decimal {
    Decimal::new(cents, 2)
}
