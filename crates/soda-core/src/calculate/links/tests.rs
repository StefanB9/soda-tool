use anyhow::{Context, Result};
use rust_decimal::Decimal;

use super::*;
use crate::{
    calculate::{Total, tests::sheet},
    layout::{Content, Formula, Value},
};

/// Finds the groups after some cells got formulas.
fn find(
    lines: &[&[(&'static str, &'static str)]],
    formulas: &[(u32, &str, &str)],
) -> Result<Vec<Linked>> {
    let (mut cells, column) = sheet(lines)?;
    for (row, header, text) in formulas {
        let at = column(header).with_context(|| format!("no column {header}"))?;
        let content = Content {
            value: Value::Number(Decimal::ONE),
            formula: Some(Formula::Own((*text).to_owned())),
        };
        cells.0.insert((*row, at), content);
    }
    Ok(linked(&cells)?)
}

fn summary(linked: &Linked) -> (Vec<&str>, &str, Vec<String>) {
    let group = &linked.group;
    let levels = group.levels.iter().map(ToString::to_string).collect();
    let members = group.members.iter().map(String::as_str).collect();
    (members, group.currency.as_str(), levels)
}

#[test]
fn test_linked_follows_a_total_row() -> Result<()> {
    let levels = [("Growth level 1", "1700"), ("Growth level 2", "2000")];
    let total: Vec<_> = levels
        .into_iter()
        .chain([
            ("Condition ID", "Temp"),
            ("status of agreement (categorisation)", "old"),
            ("Currency (manual)", "EUR"),
        ])
        .collect();
    let second = [("Condition ID", "W-2")];
    let found = find(
        &[&total, &[], &second, &[("Condition ID", "W-3")]],
        &[
            (5, "Reached Level", "CN4"),
            (6, "% Growth of PV", "$CM$5"),
            // Its own row and another sheet are no links.
            (7, "Growth level 1", "BM7+500+Info!J4"),
        ],
    )?;
    let [group] = found.as_slice() else {
        anyhow::bail!("other groups: {found:?}");
    };
    let expected = ["1700".to_owned(), "2000".to_owned()].to_vec();
    assert_eq!(summary(group), (vec!["W-1", "W-2"], "EUR", expected));
    let total = Total {
        row: 4,
        counts: false,
        volume: Some(Decimal::from(1000)),
        last_year: Some(Decimal::from(800)),
    };
    assert_eq!(group.total, Some(total));
    Ok(())
}

#[test]
fn test_linked_takes_a_row_without_a_number_as_the_total() -> Result<()> {
    let found = find(
        &[&[("Condition ID", "")], &[], &[("Condition ID", "W-2")]],
        &[(5, "% Growth of PV", "CM4"), (6, "% Growth of PV", "CM4")],
    )?;
    let group = found.first().context("no group")?;
    assert_eq!(summary(group).0, ["W-1", "W-2"]);
    let total = group.total.as_ref().context("no total")?;
    assert_eq!((total.row, total.counts), (4, true), "it counts twice");
    Ok(())
}

#[test]
fn test_linked_reads_the_real_levels_from_formulas() -> Result<()> {
    let second: &[_] = &[("Condition ID", "W-2"), ("Growth level 1", "")];
    for (formula, level) in [
        ("IF(SUM($BO4:$BO5)>13000,1,13000)", "13000"),
        ("IF(BO4+(BO5*Info!J4)>=2000,0,2000)", "2000"),
        ("IF(($BO4+($BO5/Info!$J$4))/$BM4-1<0.05,1,-1)", "0.05"),
        ("ROUNDDOWN((BO4/(BO4+(BO5/AY5)))*2500,0)", "2500"),
    ] {
        let found = find(&[&[], second], &[(4, "Growth level 1", formula)])?;
        let group = found
            .first()
            .with_context(|| format!("no group: {formula}"))?;
        assert_eq!(summary(group).2, [level], "{formula}");
        assert_eq!(group.total, None);
        assert_eq!(group.group.members.len(), 2);
    }
    Ok(())
}

#[test]
fn test_linked_needs_two_conditions_that_count() -> Result<()> {
    let old: &[_] = &[
        ("Condition ID", "W-2"),
        ("status of agreement (categorisation)", "old"),
    ];
    let formula = [(4, "Growth level 1", "BP5")];
    assert_eq!(find(&[&[], old], &formula)?, []);
    assert_eq!(find(&[&[]], &[(4, "Growth level 1", "BP900")])?, []);
    // A discount from another row is no shared level.
    let discount = [(4, "Discount level 1", "CA5")];
    assert_eq!(find(&[&[], &[("Condition ID", "W-2")]], &discount)?, []);
    Ok(())
}
