use soda_core::{ConditionFigures, Field, Quarter};

use super::*;

fn copy(id: i64) -> CheckedCopy {
    CheckedCopy {
        id,
        file_name: "book.xlsm".to_owned(),
        day: 20_811,
        quarter: Quarter::new(2026, 3),
    }
}

fn difference(kind: ChangeKind, subject: Subject, fields: &[Field]) -> Difference {
    let nothing = || Shown::Amount(None);
    Difference {
        kind,
        subject,
        supplier: "Acme".to_owned(),
        description: "Bonus".to_owned(),
        fields: fields
            .iter()
            .map(|field| (*field, nothing(), nothing()))
            .collect(),
        effect: None,
        earlier_quarter: false,
    }
}

#[test]
fn test_changes_leave_out_the_copy_itself() {
    let mut changes = Changes::new(
        Snapshot {
            conditions: [("W-1".to_owned(), ConditionFigures::default())].into(),
            ..Snapshot::default()
        },
        vec![copy(3), copy(2), copy(1)],
        Some(3),
    );
    let ids: Vec<_> = changes.others().iter().map(|copy| copy.id).collect();
    assert_eq!(ids, [2, 1]);
    assert_eq!(changes.differences(), []);
    changes.compare(Some(&Snapshot::default()));
    assert_eq!(changes.differences().len(), 1);
    changes.compare(None);
    assert_eq!(changes.differences(), []);
}

#[test]
fn test_title_and_summary_say_what_happened() {
    let condition = Subject::Condition("W-1".to_owned());
    let fields = [Field::Base, Field::Value];
    for (kind, subject, words) in [
        (
            ChangeKind::Changed,
            condition.clone(),
            ["Acme, W-1: Bonus", "Base, Value in €"],
        ),
        (
            ChangeKind::Added,
            condition.clone(),
            ["Acme, W-1: Bonus", "New condition"],
        ),
        (
            ChangeKind::Removed,
            condition,
            ["Acme, W-1: Bonus", "Removed condition"],
        ),
        (
            ChangeKind::Added,
            Subject::Figures,
            ["Acme: Bonus", "New row in Manual Entries"],
        ),
        (
            ChangeKind::Removed,
            Subject::Figures,
            ["Acme: Bonus", "Removed row in Manual Entries"],
        ),
    ] {
        let found = difference(kind, subject, &fields);
        assert_eq!([title(&found), summary(&found)], words);
    }
}

#[test]
fn test_shown_writes_shares_in_percent() {
    let share = "0.0225".parse().ok();
    assert_eq!(shown(&Shown::Share(share)), "2.25%");
    assert_eq!(shown(&Shown::Share(None)), "–");
    assert_eq!(shown(&Shown::Amount(Some(1500.into()))), "1,500.00");
    assert_eq!(shown(&Shown::Text("certain".to_owned())), "certain");
    assert_eq!(shown(&Shown::Text(String::new())), "–");
}

#[test]
fn test_copy_name_tells_copies_apart() {
    let mut copy = copy(1);
    assert_eq!(
        copy_name(&copy),
        "book.xlsm · Q3 2026 · checked on 24 Dec 2026"
    );
    copy.quarter = None;
    assert_eq!(copy_name(&copy), "book.xlsm · checked on 24 Dec 2026");
}
