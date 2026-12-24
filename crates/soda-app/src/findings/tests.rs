use std::collections::BTreeSet;

use anyhow::{Context, Result};
use soda_core::{Cause, Data, Elsewhere, ErrorReason, Place};

use super::{words::words, *};

fn finding(cause: Cause, members: &[&str]) -> Finding {
    Finding {
        cause,
        members: members.iter().map(ToString::to_string).collect(),
        places: vec![Place {
            sheet: "Info".to_owned(),
            cell: "B2".to_owned(),
            about: String::new(),
            shows: String::new(),
        }],
        effect: None,
    }
}

fn list(members: &[&str], quarter: u8, accepted: Vec<Accepted>) -> Result<FindingList> {
    let check = Check {
        quarter: Quarter::new(2026, quarter),
        snapshot: soda_core::Snapshot::default(),
        findings: vec![
            finding(Cause::NoBase, members),
            finding(Cause::BrokenChecks, &["Sum"]),
            finding(
                Cause::Outdated {
                    data: Data::Rates,
                    running: false,
                },
                &["USD"],
            ),
        ],
    };
    let today = Quarter::new(2027, 1).context("a valid quarter")?;
    Ok(FindingList::new(check, today, accepted))
}

#[test]
fn test_list_sorts_findings_into_tabs() -> Result<()> {
    let mut list = list(&["W-1"], 3, Vec::new())?;
    let shown = |list: &FindingList| FindingTab::ALL.map(|tab| list.shown(tab));
    assert_eq!(shown(&list), [vec![0], vec![2], vec![1], vec![]]);
    assert_eq!(list.acceptance(0, "  ", 5), None, "a reason is needed");
    let accepted = list.acceptance(0, " no sales ", 5).context("no reason")?;
    assert_eq!((accepted.reason.as_str(), accepted.day), ("no sales", 5));
    list.set_accepted(vec![accepted]);
    assert_eq!(shown(&list), [vec![], vec![2], vec![1], vec![0]]);
    Ok(())
}

#[test]
fn test_standing_returns_with_the_old_reason() -> Result<()> {
    let old = list(&["W-1"], 3, Vec::new())?
        .acceptance(0, "no sales", 5)
        .context("no reason")?;
    let standing = |members, quarter| -> Result<String> {
        let list = list(members, quarter, vec![old.clone()])?;
        let first = list.get(0).context("no finding")?;
        Ok(match list.standing(first) {
            Standing::New => "new".to_owned(),
            Standing::Before(old) => format!("before: {}", old.reason),
            Standing::Worse(old) => format!("worse: {}", old.reason),
            Standing::Accepted(old) => format!("accepted: {}", old.reason),
        })
    };
    assert_eq!(standing(&["W-1"], 3)?, "accepted: no sales");
    assert_eq!(standing(&["W-1", "W-2"], 3)?, "worse: no sales");
    assert_eq!(standing(&["W-1"], 4)?, "before: no sales");
    assert_eq!(standing(&["W-1"], 2)?, "new", "accepted only later");
    Ok(())
}

#[test]
fn test_list_uses_today_without_a_quarter() -> Result<()> {
    let today = Quarter::new(2027, 1).context("a valid quarter")?;
    let list = FindingList::new(Check::default(), today, Vec::new());
    assert_eq!(list.quarter(), today);
    Ok(())
}

#[test]
fn test_words_are_different_for_every_cause() {
    let supplier = || "Acme".to_owned();
    let error = |reason| Cause::Error {
        supplier: supplier(),
        reason,
    };
    let row = |elsewhere| Cause::NoRow {
        supplier: supplier(),
        identifier: "Rest".to_owned(),
        elsewhere,
    };
    let causes = [
        row(None),
        row(Some(Elsewhere {
            row: 12,
            supplier: "Bolt".to_owned(),
        })),
        Cause::NoBase,
        error(ErrorReason::NotInBase),
        error(ErrorReason::NotInEstimates),
        error(ErrorReason::Figures(7)),
        error(ErrorReason::NoCountry),
        error(ErrorReason::Unknown),
        Cause::Service {
            supplier: supplier(),
            no_country: true,
        },
        Cause::Service {
            supplier: supplier(),
            no_country: false,
        },
        Cause::Status,
        Cause::Marker,
        Cause::Period,
        Cause::BrokenChecks,
        Cause::Errors { sheet: supplier() },
    ];
    let count = causes.len();
    let mut seen = BTreeSet::new();
    for cause in causes {
        let words = words(&finding(cause, &["W-1"]));
        assert!(!words.title.is_empty() && !words.advice.is_empty());
        seen.insert(words.why);
    }
    assert_eq!(seen.len(), count);
    let hint = words(&finding(
        row(Some(Elsewhere {
            row: 12,
            supplier: "Bolt".to_owned(),
        })),
        &["W-1"],
    ));
    assert!(hint.why.contains("Row 12") && hint.why.contains("Bolt"));
}

#[test]
fn test_words_tell_running_months_from_closed_ones() {
    let words = |running| {
        let data = Data::Rates;
        words(&finding(Cause::Outdated { data, running }, &["USD"]))
    };
    assert_eq!(words(false).title, "Exchange rates: not as in the file");
    let running = words(true);
    assert_eq!(
        running.title,
        "Exchange rates: months after the quarter differ"
    );
    assert!(running.advice.starts_with("Nothing needs to be done"));
}
