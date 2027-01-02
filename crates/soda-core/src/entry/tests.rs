mod draft;
mod kind;
mod pasted;
mod replace;
mod reuse;
mod sheets;
mod sign;
mod supplement;
mod years;

use anyhow::{Context, Result};
use rust_decimal::Decimal;

use super::{EntryBook, EntryDraft, EntryField, read_entry_book};
use crate::{
    calculate::Invoicing,
    contract::{Contract, ContractTerm, Offer, TermColumns},
    layout::test_support::Cells,
    output::OutputKind,
};

pub(super) const HEAD: [&str; 38] = [
    "Link to CCH",
    "Condition ID",
    "Supplier (manual)",
    "Marker",
    "Pur. Org.",
    "Contractor",
    "SAP No.",
    "Currency (manual)",
    "Description (on JV)",
    "PoP from",
    "PoP until",
    "Validity",
    "Invoicing",
    "Considered as…",
    "JV SIGNED",
    "(valid) contract year in SODA",
    "agreed / draft",
    "status of agreement (categorisation)",
    "Condition to be not considered",
    "Comment consideration",
    "Match Manual Entries",
    "Identifier (for match only)",
    "Levels in € / %",
    "Interpolation",
    "Incremental bonus",
    "Base 2026",
    "Growth level 1",
    "Growth level 2",
    "Discount in € / %",
    "Discount level 1",
    "Discount level 2",
    "Condition date (one-off)",
    "Marker PV Share from Manual Entries",
    "To be invoiced Q1 (curr.)",
    "To be invoiced Q2 (curr.)",
    "To be invoiced Q3 (curr.)",
    "To be invoiced Q4 (curr.)",
    "value",
];
const REDUCTION: &str = "Purchase Price Reduction";

/// Number, description, invoicing, kind, source, identifier and share of a
/// row of Acme.
type Own = [&'static str; 7];

pub(super) const ROWS: [Own; 5] = [
    [
        "BON-9040",
        "Bonus Dry 30L",
        "annually",
        REDUCTION,
        "Supplier Report",
        "Dry 30L",
        "0.01",
    ],
    [
        "WKZ-9050",
        "Marketing Rabatt",
        "quarterly",
        "Service",
        "Supplier Report",
        "Total",
        "0.02",
    ],
    [
        "WKZ-9051",
        "Data",
        "quarterly",
        "Service",
        "Supplier Report",
        "Total",
        "0.03",
    ],
    [
        "WKZ-9053",
        "Autoship Discount",
        "quarterly",
        REDUCTION,
        "SAP",
        "Autoship - Sales Price",
        "0.04",
    ],
    [
        "Temp-0003",
        "Shelf",
        "quarterly",
        "Service",
        "Supplier Report",
        "Total",
        "0.01",
    ],
];

fn line(own: &Own) -> Vec<&'static str> {
    let [id, description, invoicing, kind, source, identifier, share] = *own;
    vec![
        "=HYPERLINK",
        id,
        "Acme",
        "=C&E",
        "shop",
        "Shop AG",
        "77",
        "EUR",
        description,
        "46023",
        "46387",
        "permanent",
        invoicing,
        kind,
        "yes",
        "2025",
        "agreed",
        "certain",
        "",
        "",
        source,
        identifier,
        "in €",
        "no",
        "no",
        "=1",
        "0",
        "",
        "in %",
        share,
        "",
        "",
        "",
        "=1",
        "=1",
        "=1",
        "=1",
        "=1",
    ]
}

/// The conditions with Acme's rows, one of Bolt and the template.
pub(super) fn conditions(rows: &[Own]) -> Cells {
    let mut lines: Vec<Vec<&str>> = vec![HEAD.to_vec()];
    lines.extend(rows.iter().map(line));
    let mut bolt = line(&["WKZ-9010", "Data", "annually", "Service", "", "", "0.01"]);
    bolt[2] = "Bolt";
    lines.push(bolt);
    let mut template = vec![""; HEAD.len()];
    for (at, text) in [
        (1, "_TEMP"),
        (2, "XXXX"),
        (3, "=C&E"),
        (4, "shop"),
        (22, "in €"),
        (25, "=1"),
        (37, "=1"),
    ] {
        template[at] = text;
    }
    lines.push(template);
    let lines: Vec<&[&str]> = lines.iter().map(Vec::as_slice).collect();
    Cells::new(3, &lines)
}

/// The manual figures with some of Acme's lines.
pub(super) fn figures() -> Cells {
    Cells::new(
        6,
        &[
            &[
                "Match",
                "Contractor",
                "S_ID",
                "Supplier",
                "Description",
                "Type of manual entry",
                "SAP Number",
                "Q1",
                "Q2",
                "Q3",
                "Q4",
                "t/o share",
                "currency",
                "PV 2025",
                "SAP or Supplier",
                "Month Update",
            ],
            &[
                "=D7",
                "Shop AG",
                "=1",
                "Acme",
                "Total",
                "Supplier Report",
                "77",
                "=1",
                "=1",
                "=1",
                "=1",
                "1",
                "EUR",
                "500",
                "Supplier",
                "45658",
            ],
            &[
                "=D8",
                "Shop AG",
                "=1",
                "Acme",
                "Autoship - Sales Price",
                "SAP",
                "77",
                "1",
                "2",
                "",
                "",
                "1",
                "EUR",
                "",
                "SAP",
                "45658",
            ],
        ],
    )
}

pub(super) fn book() -> Result<EntryBook> {
    Ok(read_entry_book(&conditions(&ROWS), &figures())?)
}

pub(super) fn term(name: &str, range: Option<&str>, offer: Offer) -> ContractTerm {
    ContractTerm {
        name: name.to_owned(),
        range: range.map(str::to_owned),
        offer,
        currency: "EUR".to_owned(),
        invoicing: Some(Invoicing::Quarterly),
        kind: Some(OutputKind::Service),
        interpolated: false,
        own_period: false,
        words: Vec::new(),
        columns: TermColumns::default(),
        once: None,
        limit: None,
    }
}

/// A contract for 2026 that goes on.
pub(super) fn contract() -> Contract {
    Contract {
        part: 1,
        supplier: Some("Acme".to_owned()),
        from: Some(20_454),
        until: Some(20_818),
        extended: true,
        supplement: None,
        terms: Vec::new(),
        to_read: Vec::new(),
        columns: Vec::new(),
    }
}

pub(super) fn share(percent: i64) -> Offer {
    Offer::Share(Decimal::new(percent, 2).normalize())
}

/// A complete draft.
pub(super) fn draft() -> Result<EntryDraft> {
    let mut draft = book()?.prefill(&contract(), &term("Newsletter", None, share(3)), "Acme");
    draft.set(EntryField::Number, "WKZ-9054");
    Ok(draft)
}

pub(super) fn value(draft: &EntryDraft, field: EntryField) -> Result<&str> {
    draft.get(field).with_context(|| format!("no {field:?}"))
}
