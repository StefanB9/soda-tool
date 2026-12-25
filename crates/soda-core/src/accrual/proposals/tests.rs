use anyhow::Result;

use super::*;
use crate::layout::test_support::Cells;

const CONDITIONS: [&str; 7] = [
    "Condition ID",
    "Supplier (manual)",
    "Contractor",
    "Description (on JV)",
    "Considered as…",
    "status of agreement (categorisation)",
    "value YE est. (€)",
];

fn read(conditions: &[[&str; 7]], estimates: &[[&str; 4]]) -> Result<Proposals> {
    let mut rows: Vec<&[&str]> = vec![&CONDITIONS];
    rows.extend(conditions.iter().map(<[_; 7]>::as_slice));
    let conditions = Cells::new(3, &rows);
    let mut rows: Vec<&[&str]> = vec![&[
        "Supplier (manual)",
        "Contractor",
        "Status SAT",
        "Delta Actual",
    ]];
    rows.extend(estimates.iter().map(<[_; 4]>::as_slice));
    let estimates = Cells::new(1, &rows);
    Ok(Proposals::read(&ProposalSheets {
        conditions: &conditions,
        estimates: &estimates,
    })?)
}

#[test]
fn test_proposals_find_drafts_with_a_value() -> Result<()> {
    let found = read(
        &[
            [
                "W-1", "Acme", "Shop AG", "Bonus", "Service", "certain", "100",
            ],
            [
                "T-1",
                "Acme",
                "Shop AG",
                "Promotion",
                "Service",
                "probable",
                "30",
            ],
            [
                "T-2", "Acme", "Shop AG", "Nothing", "Service", "probable", "0",
            ],
            ["T-3", "Acme", "Shop AG", "Over", "Service", "old", "30"],
        ],
        &[],
    )?;
    let ids: Vec<_> = found
        .drafts
        .iter()
        .map(|draft| (draft.id.as_str(), draft.value))
        .collect();
    assert_eq!(ids, [("T-1", Decimal::from(30))]);
    Ok(())
}

#[test]
fn test_proposals_split_estimates_like_the_conditions() -> Result<()> {
    let reduction = "Purchase Price Reduction";
    let found = read(
        &[
            ["W-1", "Acme", "Shop AG", "", "Service", "certain", "75"],
            ["W-2", "Acme", "Shop AG", "", reduction, "certain", "25"],
            ["W-3", "Acme", "Shop Ltd", "", reduction, "certain", "900"],
        ],
        &[
            ["Acme", "Shop AG", "signed", "40"],
            ["Bolt", "Shop AG", "in negotiation", "-7"],
            ["Dune", "Shop AG", "signed", "0"],
            ["Dune", "Shop AG", "signed", "#N/A"],
            ["", "", "", "40"],
            ["Echo", "Shop Ltd", "signed", "5"],
            ["Echo", "Shop SL", "signed", "5"],
        ],
    )?;
    let estimate =
        |supplier: &str, contractor: &str, status: &str, missing: i64, reduction| Estimate {
            supplier: supplier.to_owned(),
            contractor: contractor.to_owned(),
            status: status.to_owned(),
            missing: missing.into(),
            reduction,
        };
    assert_eq!(
        found.estimates,
        [
            estimate("Acme", "Shop AG", "signed", 40, Some(Decimal::new(25, 2))),
            estimate("Bolt", "Shop AG", "in negotiation", -7, Some(Decimal::ZERO)),
            estimate("Echo", "Shop Ltd", "signed", 5, Some(Decimal::ONE)),
            estimate("Echo", "Shop SL", "signed", 5, None),
        ]
    );
    Ok(())
}
