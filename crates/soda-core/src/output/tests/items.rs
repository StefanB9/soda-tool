use std::collections::BTreeSet;

use anyhow::{Context, Result, bail};
use proptest::prelude::*;
use rust_decimal::Decimal;

use super::{super::*, book, cents, files, line, open, quarter};
use crate::Value;

const SERVICE: (&str, &str) = ("Considered as…", "Service");

fn billed(amount: i64) -> Result<Billed> {
    Ok(Billed {
        condition: "W-1".to_owned(),
        quarter: quarter(3)?,
        amount: cents(amount),
        replaces: false,
        before: None,
        shares: vec![Share {
            account: "9".to_owned(),
            share: Decimal::ONE,
        }],
    })
}

fn only(items: Vec<OutputItem>) -> Result<OutputItem> {
    match <[_; 1]>::try_from(items) {
        Ok([item]) => Ok(item),
        Err(items) => bail!("not one item: {items:?}"),
    }
}

fn billing(items: Vec<OutputItem>) -> Result<Billing> {
    match only(items)?.state {
        Progress::Open(billing) => Ok(billing),
        other => bail!("not open: {other:?}"),
    }
}

fn hold(items: Vec<OutputItem>) -> Result<Hold> {
    match only(items)?.state {
        Progress::Held(hold) => Ok(hold),
        other => bail!("not held: {other:?}"),
    }
}

#[test]
fn test_items_offers_what_was_never_invoiced() -> Result<()> {
    let found = billing(open(&[line(&[])], &[])?)?;
    assert_eq!(found.amount, cents(2000));
    assert!(!found.replaces);
    assert_eq!(found.period.to_string(), "0107202630092026");
    assert_eq!(found.workbook_period, None);
    let accounts: Vec<_> = found
        .split
        .shares
        .iter()
        .map(|s| s.account.as_str())
        .collect();
    assert_eq!(accounts, ["7", "8"]);
    Ok(())
}

#[test]
fn test_items_skips_what_does_not_count() -> Result<()> {
    let nothing = line(&[("To be invoiced Q3 (curr.)", "0")]);
    let old = line(&[("status of agreement (categorisation)", "old")]);
    let later = line(&[
        ("To be invoiced Q3 (curr.)", "0"),
        ("To be invoiced Q4 (curr.)", "5"),
    ]);
    assert_eq!(open(&[nothing, old, later], &[])?, []);
    Ok(())
}

#[test]
fn test_items_bills_a_change() -> Result<()> {
    // (kind, billed before, amount, replaces)
    for (kind, before, amount, replaces) in [
        ("Purchase Price Reduction", 1500, 500, false),
        ("Purchase Price Reduction", 2500, 2000, true),
        ("Service", 1500, 2000, true),
        ("Service", 2500, 2000, true),
    ] {
        let lines = [line(&[("Considered as…", kind)])];
        let item = only(open(&lines, &[billed(before)?])?)?;
        assert_eq!(item.invoiced, Some(cents(before)));
        let Progress::Open(found) = item.state else {
            bail!("not open: {item:?}");
        };
        assert_eq!((found.amount, found.replaces), (cents(amount), replaces));
    }
    // Every account line was rounded on its own.
    let item = only(open(&[line(&[])], &[billed(1996)?])?)?;
    assert_eq!(item.state, Progress::Done);
    Ok(())
}

#[test]
fn test_items_lets_sap_decide_once_it_shows_an_amount() -> Result<()> {
    let sap = |amount| [line(&[("Actually invoiced (curr.) Q3", amount)])];
    let item = only(open(&sap("20"), &[])?)?;
    assert_eq!((item.state, item.mismatch), (Progress::Done, None));
    let item = only(open(&sap("15"), &[billed(2000)?])?)?;
    assert_eq!(item.invoiced, Some(cents(1500)));
    assert_eq!(item.mismatch, Some(cents(2000)));
    // SAP still shows what it showed when the correction was written.
    let mut correction = billed(500)?;
    correction.before = Some(Before {
        invoiced: cents(1500),
        sap: cents(1500),
    });
    let item = only(open(&sap("15"), &[billed(1500)?, correction])?)?;
    assert_eq!((item.state, item.mismatch), (Progress::Done, None));
    Ok(())
}

#[test]
fn test_items_counts_a_past_file_that_sap_has_not_posted() -> Result<()> {
    // The file of Q3 has a late line for Q1; SAP shows Q1 but nothing of Q3.
    let lines = |due, sap_q3| {
        [
            line(&[
                SERVICE,
                ("To be invoiced Q1 (curr.)", due),
                ("Actually invoiced (curr.) Q1", "10"),
                ("To be invoiced Q3 (curr.)", "0"),
            ]),
            line(&[
                SERVICE,
                ("Condition ID", "W-2"),
                ("Actually invoiced (curr.) Q3", sap_q3),
            ]),
        ]
    };
    let file = |replaces| {
        let late = Billed {
            quarter: quarter(1)?,
            replaces,
            ..billed(300)?
        };
        let own = Billed {
            condition: "W-2".to_owned(),
            ..billed(2000)?
        };
        anyhow::Ok(vec![late, own])
    };
    let first = |due, sap_q3, replaces| {
        let book = book(&lines(due, sap_q3))?;
        let found = items(&book, quarter(3)?, &[file(replaces)?], &BTreeSet::new());
        let item = found.into_iter().next().context("no item")?;
        anyhow::Ok((item.invoiced, item.state == Progress::Done))
    };
    // Its lines state the full amount, whether or not they cancel the old one.
    assert_eq!(first("3", "0", false)?, (Some(cents(300)), true));
    assert_eq!(first("3", "0", true)?, (Some(cents(300)), true));
    let listed = book(&lines("10", "0"))?;
    let same = Billed {
        quarter: quarter(1)?,
        ..billed(1000)?
    };
    let own = |line: &Billed| vec![line.clone()];
    let twice = [own(&same), vec![same.clone(), file(false)?.remove(1)]];
    let found = items(&listed, quarter(3)?, &twice, &BTreeSet::new());
    let item = found.first().context("no item")?;
    assert_eq!(
        item.invoiced,
        Some(cents(1000)),
        "listed again, not billed again"
    );
    assert_eq!(item.state, Progress::Done);
    // Now SAP has the file, so its amounts count.
    assert_eq!(first("13", "20", false)?, (Some(cents(1000)), false));
    Ok(())
}

#[test]
fn test_items_holds_back_what_cannot_be_billed() -> Result<()> {
    let held = |changes: &[_]| hold(open(&[line(changes)], &[])?);
    assert_eq!(held(&[("To be invoiced Q3 (curr.)", "#N/A")])?, Hold::Error);
    assert_eq!(
        held(&[("To be invoiced Q3 (curr.)", "-3")])?,
        Hold::Negative
    );
    assert_eq!(held(&[("Manual Invoicing", "yes")])?, Hold::Manual);
    assert_eq!(held(&[("SAP No.", "")])?, Hold::NoSapNumber);
    assert_eq!(
        held(&[("DE Local PV Share", "0.5")])?,
        Hold::Shares(cents(90))
    );
    let empty = [("DE Local PV Share", ""), ("DE Imports PV Share", "")];
    assert_eq!(held(&empty)?, Hold::NoSplit);
    let one_off = [("Invoicing", "one-off"), ("period of performance", "soon")];
    assert_eq!(held(&one_off)?, Hold::NoPeriod);
    assert_eq!(held(&[("Invoicing", "monthly")])?, Hold::NoPeriod);
    let nothing_left = [line(&[("To be invoiced Q3 (curr.)", "0")])];
    assert_eq!(
        hold(open(&nothing_left, &[billed(500)?])?)?,
        Hold::NothingLeft
    );
    let doubted = BTreeSet::from(["W-1".to_owned()]);
    let found = items(&book(&[line(&[])])?, quarter(3)?, &[], &doubted);
    assert_eq!(hold(found)?, Hold::Unconfirmed);
    Ok(())
}

#[test]
fn test_items_needs_the_split_of_the_same_quarter() -> Result<()> {
    let earlier = [
        ("To be invoiced Q1 (curr.)", "10"),
        ("To be invoiced Q3 (curr.)", "0"),
    ];
    assert_eq!(
        hold(open(&[line(&earlier)], &[])?)?,
        Hold::OtherQuarter(quarter(1)?)
    );
    // An earlier file knows the split.
    let mut before = billed(600)?;
    before.quarter = quarter(1)?;
    let found = billing(open(&[line(&earlier)], &[before])?)?;
    assert_eq!(found.amount, cents(400));
    assert_eq!(found.split.shares.len(), 1);
    // A service has none.
    let service = [earlier[0], earlier[1], SERVICE];
    let found = billing(open(&[line(&service)], &[])?)?;
    assert_eq!(found.period.to_string(), "0101202631032026");
    Ok(())
}

#[test]
fn test_items_compares_the_period() -> Result<()> {
    let whole_year = ("period of performance", "0101202631122026");
    let found = billing(open(&[line(&[whole_year])], &[])?)?;
    assert_eq!(found.period.to_string(), "0107202630092026");
    let workbook = found.workbook_period.context("no difference")?;
    assert_eq!(workbook.to_string(), "0101202631122026");
    let one_off = line(&[whole_year, ("Invoicing", "one-off")]);
    let found = billing(open(&[one_off], &[])?)?;
    assert_eq!(found.period.to_string(), "0101202631122026");
    assert_eq!(found.workbook_period, None);
    Ok(())
}

#[test]
fn test_output_book_reads_a_condition() -> Result<()> {
    let book = book(&[line(&[("Different Invoice Recipient", "88")])])?;
    let found = book.conditions.first().context("no condition")?;
    assert_eq!(found.recipient, "88");
    assert_eq!(found.sap_number, "77");
    assert_eq!(found.sap_name, "Acme Ltd.");
    assert_eq!(found.kind, OutputKind::PriceReduction);
    assert_eq!(found.base(quarter(3)?), Some(1000.into()));
    assert_eq!(book.upload_rows, 3);
    let bad = crate::layout::test_support::Cells::new(1, &[&["Condition ID"]]);
    let upload = crate::layout::test_support::Cells::new(1, &[&["Total"]]);
    let sheets = OutputSheets {
        conditions: &bad,
        upload: &upload,
        quarter: quarter(3)?,
    };
    assert!(OutputBook::read(&sheets).is_err());
    assert_eq!(Value::default(), Value::Empty);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_nothing_is_open_after_billing(
        service in any::<bool>(),
        due in 1_i64..10_000_000,
        sap in prop_oneof![Just(0_i64), 1_i64..10_000_000],
        before in proptest::collection::vec((1_i64..10_000_000, any::<bool>()), 0..4),
    ) {
        let settled = (|| {
            let changes = if service { vec![SERVICE] } else { Vec::new() };
            let mut book = book(&[line(&changes)])?;
            let condition = book.conditions.first_mut().context("no condition")?;
            condition.due[2] = Some(cents(due));
            condition.invoiced[2] = cents(sap);
            let mut history = before
                .into_iter()
                .map(|(amount, replaces)| Ok(Billed { replaces, ..billed(amount)? }))
                .collect::<Result<Vec<_>>>()?;
            let item = only(items(&book, quarter(3)?, &files(&history), &BTreeSet::new()))?;
            if let Some(line) = book.billed(&item) {
                anyhow::ensure!(line.amount > Decimal::ZERO, "negative: {line:?}");
                history.push(line);
            }
            let after = only(items(&book, quarter(3)?, &files(&history), &BTreeSet::new()))?;
            Ok(after.state)
        })();
        match settled {
            Ok(state) => prop_assert_eq!(state, Progress::Done),
            Err(error) => prop_assert!(false, "{error:#}"),
        }
    }
}
