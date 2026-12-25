use anyhow::{Context, Result};
use proptest::prelude::*;

use super::*;

fn condition(status: &str, percent: i64, base: i64, value: i64) -> ConditionFigures {
    ConditionFigures {
        supplier: "Acme".to_owned(),
        description: "Bonus".to_owned(),
        status: status.to_owned(),
        percent: Some(Decimal::new(percent, 2)),
        base: Some(base.into()),
        value: Some(value.into()),
    }
}

fn copy(conditions: &[(&str, ConditionFigures)], rows: &[(&str, [Option<i64>; 4])]) -> Snapshot {
    Snapshot {
        quarter: Quarter::new(2026, 3),
        conditions: conditions
            .iter()
            .map(|(id, figures)| ((*id).to_owned(), figures.clone()))
            .collect(),
        figures: rows
            .iter()
            .map(|(description, figures)| {
                let name = FigureName {
                    supplier: "Acme".to_owned(),
                    description: (*description).to_owned(),
                };
                (name, figures.map(|figure| figure.map(Decimal::from)))
            })
            .collect(),
    }
}

#[test]
fn test_since_lists_conditions_by_their_effect() {
    let old = copy(
        &[
            ("A", condition("certain", 2, 100, 2)),
            ("B", condition("certain", 2, 100, 2)),
            ("C", condition("certain", 2, 1000, 20)),
            ("D", condition("certain", 2, 100, 2)),
        ],
        &[],
    );
    let new = copy(
        &[
            ("A", condition("certain", 2, 100, 2)),
            ("B", condition("old, not considered", 3, 100, 3)),
            ("D", condition("certain", 2, 600, 12)),
            ("E", condition("probable", 1, 500, 5)),
        ],
        &[],
    );
    let found: Vec<_> = new
        .since(&old)
        .into_iter()
        .map(|difference| {
            let fields: Vec<_> = difference.fields.iter().map(|field| field.0).collect();
            (
                difference.subject,
                difference.kind,
                difference.effect,
                fields,
            )
        })
        .collect();
    let subject = |id: &str| Subject::Condition(id.to_owned());
    let all = vec![Field::Status, Field::Percent, Field::Base, Field::Value];
    assert_eq!(
        found,
        [
            (
                subject("C"),
                ChangeKind::Removed,
                Some((-20).into()),
                all.clone()
            ),
            (
                subject("D"),
                ChangeKind::Changed,
                Some(10.into()),
                vec![Field::Base, Field::Value]
            ),
            (subject("E"), ChangeKind::Added, Some(5.into()), all),
            (
                subject("B"),
                ChangeKind::Changed,
                Some(1.into()),
                vec![Field::Status, Field::Percent, Field::Value]
            ),
        ]
    );
}

#[test]
fn test_since_puts_earlier_quarters_first() -> Result<()> {
    let old = copy(
        &[],
        &[
            ("Dry", [Some(1), Some(2), None, None]),
            ("Total", [Some(1), Some(2), None, None]),
        ],
    );
    let new = copy(
        &[],
        &[
            ("Dry", [Some(1), Some(2), Some(3), None]),
            ("Total", [Some(1), Some(5), Some(3), None]),
        ],
    );
    let found = new.since(&old);
    let names: Vec<_> = found
        .iter()
        .map(|difference| (difference.description.as_str(), difference.earlier_quarter))
        .collect();
    assert_eq!(names, [("Total", true), ("Dry", false)]);
    let first = found.first().context("nothing found")?;
    assert_eq!(
        first.fields,
        [
            (
                Field::Quarter(2),
                Shown::Amount(Some(2.into())),
                Shown::Amount(Some(5.into()))
            ),
            (
                Field::Quarter(3),
                Shown::Amount(None),
                Shown::Amount(Some(3.into()))
            ),
        ]
    );
    Ok(())
}

#[test]
fn test_since_ignores_rounding() {
    let mut old = condition("certain", 2, 100, 2);
    let new = old.clone();
    old.base = Some(Decimal::new(10_001, 2));
    old.percent = Some(Decimal::new(200_000_001, 10));
    let found = copy(&[("A", new)], &[]).since(&copy(&[("A", old)], &[]));
    assert_eq!(found, []);
}

#[test]
fn test_field_names_its_quarter() {
    assert_eq!(Field::Quarter(2).to_string(), "Q2");
    assert_eq!(Field::Percent.to_string(), "Reached %");
}

fn any_copy() -> impl Strategy<Value = Snapshot> {
    let conditions = proptest::collection::btree_map("[A-F]", (0_i64..9, 0_i64..9), 0..6);
    let rows = proptest::collection::btree_map("[a-f]", proptest::option::of(0_i64..9), 0..6);
    (conditions, rows).prop_map(|(conditions, rows)| {
        let conditions: Vec<_> = conditions
            .iter()
            .map(|(id, (base, value))| (id.as_str(), condition("certain", 2, *base, *value)))
            .collect();
        let rows: Vec<_> = rows
            .iter()
            .map(|(name, figure)| (name.as_str(), [*figure, None, None, None]))
            .collect();
        copy(&conditions, &rows)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_effects_add_up_to_the_change_of_all_values(old in any_copy(), new in any_copy()) {
        let total = |copy: &Snapshot| -> Decimal {
            copy.conditions.values().filter_map(|figures| figures.value).sum()
        };
        let found = new.since(&old);
        let effects: Decimal = found.iter().filter_map(|difference| difference.effect).sum();
        prop_assert_eq!(effects, total(&new) - total(&old));
        prop_assert_eq!(new.since(&new), []);
        prop_assert_eq!(found.len(), old.since(&new).len());
    }
}
