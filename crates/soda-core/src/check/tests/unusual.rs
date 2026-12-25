//! Entries that are probably typing mistakes.

use super::*;
use crate::check::unusual::{Order, order};

/// The causes of the unusual findings, with their members and cells.
fn unusual(conditions: Vec<Vec<&'static str>>) -> Result<Vec<(Cause, usize, Vec<String>)>> {
    let check = Fixture::new(conditions).check()?;
    Ok(check
        .findings
        .into_iter()
        .filter(|finding| finding.group() == Group::Unusual)
        .map(|finding| {
            let cells = finding.places.into_iter().map(|place| place.cell);
            (finding.cause, finding.members.len(), cells.collect())
        })
        .collect())
}

fn known(all: &[(&str, &[&str])]) -> Result<KnownDiscounts> {
    all.iter()
        .map(|(condition, percents)| {
            let percents: Result<_, _> = percents.iter().map(|percent| percent.parse()).collect();
            Ok(((*condition).to_owned(), percents?))
        })
        .collect()
}

#[test]
fn test_check_finds_a_number_used_twice() -> Result<()> {
    let found = unusual(vec![
        line(&[])?,
        line(&[("Condition ID", "w-1")])?,
        line(&[("Condition ID", "W-2")])?,
        // It does not count, so nothing gets mixed up.
        line(&[
            ("Condition ID", "W-2"),
            ("Condition to be not considered", "x"),
        ])?,
    ])?;
    let cause = Cause::SameNumber {
        condition: "W-1".to_owned(),
    };
    assert_eq!(found, [(cause, 2, vec!["A4".to_owned(), "A5".to_owned()])]);
    Ok(())
}

#[test]
fn test_check_finds_levels_out_of_order() -> Result<()> {
    let supplier = "Acme".to_owned();
    let levels = |id, second: [&'static str; 2], third: [&'static str; 2]| {
        line(&[
            ("Condition ID", id),
            ("Growth level 2", second[0]),
            ("Discount level 2", second[1]),
            ("Growth level 3", third[0]),
            ("Discount level 3", third[1]),
        ])
    };
    let found = unusual(vec![
        levels("W-1", ["100", "0.03"], ["200", "0.04"])?,
        levels("W-2", ["100", "0.03"], ["50", "0.04"])?,
        levels("W-3", ["100", "0.01"], ["", ""])?,
        levels("W-4", ["0", "0.03"], ["", ""])?,
        // Only the discount says that a level is in use.
        levels("W-5", ["0", ""], ["0", ""])?,
    ])?;
    let order = Cause::LevelOrder {
        supplier: supplier.clone(),
    };
    let start = Cause::SameStart { supplier };
    assert_eq!(
        found,
        [
            (order, 2, vec!["AF5".to_owned(), "AE6".to_owned()]),
            (start, 1, vec!["AD7".to_owned()]),
        ]
    );
    Ok(())
}

#[test]
fn test_unusual_findings_are_told_apart() {
    let causes = [
        Cause::SameNumber {
            condition: "A".to_owned(),
        },
        Cause::LevelOrder {
            supplier: "A".to_owned(),
        },
        Cause::SameStart {
            supplier: "A".to_owned(),
        },
        Cause::HighDiscount {
            condition: "A".to_owned(),
            supplier: "A".to_owned(),
            percent: Decimal::ONE,
            before: None,
        },
    ];
    let keys: BTreeSet<String> = causes
        .into_iter()
        .map(|cause| {
            let finding = Finding {
                cause,
                members: BTreeSet::new(),
                places: Vec::new(),
                effect: None,
            };
            assert_eq!(finding.group(), Group::Unusual);
            finding.key()
        })
        .collect();
    assert_eq!(keys.len(), 4);
}

#[test]
fn test_compare_discounts_reports_new_and_changed_ones() -> Result<()> {
    let check = |changes: &[(&str, &'static str)]| Fixture::new(vec![line(changes)?]).check();
    let compare = |changes: &[(&str, &'static str)], known: &KnownDiscounts| -> Result<_> {
        let mut check = check(changes)?;
        let remember = check.compare_discounts(known);
        let found = check.findings.into_iter().find_map(|finding| {
            let Cause::HighDiscount {
                percent, before, ..
            } = finding.cause
            else {
                return None;
            };
            Some((percent.to_string(), before.map(|before| before.to_string())))
        });
        Ok((found, remember.len()))
    };
    let high = [("Discount level 1", "0.2")];
    let was = |before: Option<&str>| Some(("0.2".to_owned(), before.map(str::to_owned)));
    // The first copy counts as known.
    assert_eq!(compare(&high, &KnownDiscounts::new())?, (None, 1));
    let other = known(&[("W-9", &["0.02"])])?;
    assert_eq!(compare(&high, &other)?, (was(None), 0));
    let low = known(&[("W-1", &["0.02"])])?;
    assert_eq!(compare(&high, &low)?, (was(Some("0.02")), 0));
    // Confirmed once, it is known for good.
    assert_eq!(
        compare(&high, &known(&[("W-1", &["0.02", "0.2"])])?)?,
        (None, 0)
    );
    assert_eq!(
        compare(&high, &known(&[("W-1", &["0.2", "0.02"])])?)?,
        (None, 1)
    );
    // 5% is not high yet, and an amount is no percentage.
    assert_eq!(compare(&[("Discount level 1", "0.05")], &low)?, (None, 1));
    let amount = [("Discount level 1", "500"), ("Discount in € / %", "in €")];
    assert_eq!(compare(&amount, &low)?, (None, 0));
    // The highest level counts.
    let levels = [("Growth level 2", "100"), ("Discount level 2", "0.2")];
    assert_eq!(compare(&levels, &low)?, (was(Some("0.02")), 0));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_order_accepts_rising_levels_only(
        steps in prop::collection::vec((1_i64..1000, 0_i64..100), 2..10),
        first in -1000_i64..1000,
        at in 0_usize..8,
    ) {
        let mut levels = vec![(Decimal::from(first), Decimal::ONE)];
        for (start, discount) in steps {
            let (last, percent) = levels[levels.len() - 1];
            levels.push((last + Decimal::from(start), percent + Decimal::from(discount)));
        }
        prop_assert_eq!(order(&levels), Order::default());
        let at = at % (levels.len() - 1);
        let mut same = levels.clone();
        same[at + 1].0 = same[at].0;
        prop_assert_eq!(order(&same).same_start, Some(at + 1));
        let mut lower = levels.clone();
        lower[at + 1].1 = lower[at].1 - Decimal::ONE;
        prop_assert_eq!(order(&lower).lower_discount, Some(at + 1));
        levels.swap(at, at + 1);
        prop_assert!(order(&levels).lower_start.is_some());
    }
}
