use anyhow::{Context, Result};

use super::{super::*, cents, quarter};
use crate::{CoreError, layout::test_support::Cells};

pub(super) const PRICE_HEAD: [&str; 18] = [
    "Scenario",
    "Sachkonto",
    "Konto",
    "Condition ID SAP",
    "SAP No.",
    "SAP Name",
    "Company SAP",
    "Description (on JV)",
    "reached Level in %",
    "reached Level in currency",
    "BASE Q1 CLOSING",
    "DE Imports PV Share",
    "DE Imports PV value",
    "DE Imports Cond.Net",
    "Invoicing",
    "Currency",
    "Period Of Performance",
    "Comment SB",
];

const SERVICE_HEAD: [[&str; 13]; 3] = [
    [
        "Sold-to",
        "Ship-to",
        "WKZ-ID",
        "Billing Date",
        "Order Reason",
        "Order Currency",
        "WKZ-Basis",
        "WKZ%",
        "Amount",
        "Service Period Start",
        "Service Period End",
        "",
        "",
    ],
    ["", "", "", "", "", "", "Z1", "Z2", "Z3", "", "", "", "100"],
    [
        "A",
        "B",
        "C",
        "D",
        "E",
        "F",
        "G",
        "H",
        "I",
        "J",
        "K",
        "Comment X",
        "Check",
    ],
];

pub(super) fn price_file() -> Result<PastFile> {
    let mut head = PRICE_HEAD.to_vec();
    head.push("check");
    let old = |id, account, share, net, comment| {
        [
            "10000",
            account,
            "",
            id,
            "77",
            "Acme Ltd.",
            "10",
            "Bonus",
            "2",
            "",
            "1000",
            share,
            "400",
            net,
            "quarterly",
            "EUR",
            "0107202630092026",
            comment,
            "=1+1",
        ]
    };
    let rows = [
        old("W-1/26Q3", "7", "40", "8", ""),
        old("W-1/26Q3", "8", "60", "12.004", ""),
        old("W-1/26Q2", "8", "100", "5", "Cancel Old"),
    ];
    let mut lines: Vec<&[&str]> = vec![&head];
    lines.extend(rows.iter().map(<[_; 19]>::as_slice));
    let found = PastFile::read("Final", &Cells::new(1, &lines))?;
    found.context("not recognised")
}

pub(super) fn service_file() -> Result<PastFile> {
    let rows: [[&str; 13]; 2] = [
        [
            "77",
            "77",
            "W-2/26Q3",
            "",
            "=IF(I4=\"\",\"R0\",\"R1\")",
            "EUR",
            "",
            "",
            "50",
            "46204",
            "46295",
            "",
            "",
        ],
        [
            "77",
            "77",
            "W-3/26Q3",
            "",
            "R1",
            "USD",
            "1000",
            "2.5",
            "",
            "46204",
            "46295",
            "Cancel Old",
            "",
        ],
    ];
    let mut lines: Vec<&[&str]> = SERVICE_HEAD.iter().map(<[_; 13]>::as_slice).collect();
    lines.extend(rows.iter().map(<[_; 13]>::as_slice));
    let found = PastFile::read("Sheet1", &Cells::new(1, &lines))?;
    found.context("not recognised")
}

#[test]
fn test_past_file_reads_a_price_reduction_file() -> Result<()> {
    let file = price_file()?;
    assert_eq!(file.layout.kind, OutputKind::PriceReduction);
    assert_eq!(file.layout.sheet, "Final");
    assert_eq!(file.layout.head, [PRICE_HEAD.map(str::to_owned)]);
    assert_eq!(file.reasons, None);
    let [first, second] = file.billed.as_slice() else {
        anyhow::bail!("not two conditions: {:?}", file.billed);
    };
    assert_eq!(
        (first.condition.as_str(), first.quarter),
        ("W-1", quarter(2)?)
    );
    assert_eq!((first.amount, first.replaces), (cents(500), true));
    assert_eq!((second.amount, second.replaces), (cents(2000), false));
    let shares: Vec<_> = second.shares.iter().map(|share| share.share).collect();
    assert_eq!(shares, [cents(40), cents(60)]);
    Ok(())
}

#[test]
fn test_past_file_reads_a_service_file() -> Result<()> {
    let file = service_file()?;
    assert_eq!(file.layout.kind, OutputKind::Service);
    assert_eq!(file.layout.head.len(), 3);
    assert!(
        file.layout.head.iter().all(|row| row.len() == 12),
        "without checks"
    );
    let reasons = file.reasons.context("no reasons")?;
    assert_eq!(
        (reasons.percent.as_str(), reasons.fixed.as_str()),
        ("R0", "R1")
    );
    let amounts: Vec<_> = file
        .billed
        .iter()
        .map(|line| (line.amount, line.replaces))
        .collect();
    assert_eq!(amounts, [(cents(5000), false), (cents(2500), true)]);
    Ok(())
}

#[test]
fn test_past_file_names_what_it_cannot_read() -> Result<()> {
    assert_eq!(
        PastFile::read("Other", &Cells::new(1, &[&["Supplier"]]))?,
        None
    );
    let read = |id, net| {
        let mut row = [""; 18];
        (row[1], row[3], row[11], row[13]) = ("7", id, "100", net);
        PastFile::read("Final", &Cells::new(1, &[&PRICE_HEAD, &row])).err()
    };
    let bad = |reason| Some(CoreError::BadOutput { row: 2, reason });
    assert_eq!(read("W-1", "5"), bad("no quarter in its condition ID"));
    assert_eq!(read("W-1/26Q5", "5"), bad("no quarter in its condition ID"));
    assert_eq!(read("W-1/26Q3", "#N/A"), bad("no amount"));
    Ok(())
}
