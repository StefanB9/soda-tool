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
            ..Place::default()
        }],
        effect: None,
    }
}

fn list(members: &[&str], quarter: u8, accepted: Vec<Accepted>) -> Result<FindingList> {
    let check = Check {
        quarter: Quarter::new(2026, quarter),
        snapshot: soda_core::Snapshot::default(),
        discounts: Vec::new(),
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
    assert_eq!(shown(&list), [vec![0], vec![], vec![2], vec![1], vec![]]);
    assert_eq!(list.acceptance(1, "  ", 5), None, "a reason is needed");
    let all = ["W-1".to_owned(), "gone".to_owned()].into();
    assert_eq!(list.condition_acceptances(0, &all, " ", 5), []);
    let accepted = list.condition_acceptances(0, &all, " no sales ", 5);
    let [accepted] = <[Accepted; 1]>::try_from(accepted)
        .map_err(|found| anyhow::anyhow!("only W-1 is in it: {found:?}"))?;
    assert_eq!((accepted.reason.as_str(), accepted.day), ("no sales", 5));
    list.set_accepted(vec![accepted]);
    assert_eq!(shown(&list), [vec![], vec![], vec![2], vec![1], vec![0]]);
    Ok(())
}

#[test]
fn test_standing_returns_with_the_old_reason() -> Result<()> {
    // The broken checks are accepted as a whole.
    let old = list(&[], 3, Vec::new())?
        .acceptance(1, "known", 5)
        .context("no reason")?;
    let standing = |members: &[&str], quarter| -> Result<String> {
        let check = Check {
            quarter: Quarter::new(2026, quarter),
            findings: vec![finding(Cause::BrokenChecks, members)],
            ..Check::default()
        };
        let today = Quarter::new(2027, 1).context("a valid quarter")?;
        let list = FindingList::new(check, today, vec![old.clone()]);
        let first = list.get(0).context("no finding")?;
        Ok(match list.standing(first) {
            Standing::New => "new".to_owned(),
            Standing::Before(old) => format!("before: {}", old.reason),
            Standing::Worse(old) => format!("worse: {}", old.reason),
            Standing::Accepted(old) => format!("accepted: {}", old.reason),
        })
    };
    assert_eq!(standing(&["Sum"], 3)?, "accepted: known");
    assert_eq!(standing(&["Sum", "Total"], 3)?, "worse: known");
    assert_eq!(standing(&["Sum"], 4)?, "before: known");
    assert_eq!(standing(&["Sum"], 2)?, "new", "accepted only later");
    Ok(())
}

#[test]
fn test_list_keeps_a_reason_for_each_condition() -> Result<()> {
    let first = list(&["W-1", "W-2"], 3, Vec::new())?;
    let mut accepted = first.condition_acceptances(0, &["W-1".to_owned()].into(), "sold out", 5);
    accepted.extend(first.condition_acceptances(0, &["W-2".to_owned()].into(), "delisted", 6));
    let shown = |members, quarter| -> Result<_> {
        let list = list(members, quarter, accepted.clone())?;
        let found = list.get(0).context("no finding")?;
        let conditions: Vec<String> = list
            .conditions(found)
            .into_iter()
            .map(|(condition, standing)| {
                let reason = standing.accepted().map_or("", |old| old.reason.as_str());
                format!("{condition} {} {reason}", standing.is_accepted())
            })
            .collect();
        let is_done = list.shown(FindingTab::Accepted) == [0];
        Ok((conditions, list.state(found), is_done))
    };
    let (conditions, state, is_done) = shown(&["W-1", "W-2"], 3)?;
    assert_eq!(conditions, ["W-1 true sold out", "W-2 true delisted"]);
    assert_eq!((state, is_done), (None, true));
    let (conditions, state, is_done) = shown(&["W-0", "W-1", "W-2", "W-3"], 3)?;
    let open = [
        "W-0 false ",
        "W-3 false ",
        "W-1 true sold out",
        "W-2 true delisted",
    ];
    assert_eq!(conditions, open, "the open ones come first");
    assert_eq!((state.as_deref(), is_done), (Some("2 of 4 open"), false));
    let (_, state, is_done) = shown(&["W-1"], 4)?;
    assert_eq!(
        (state.as_deref(), is_done),
        (Some("Accepted before"), false)
    );
    Ok(())
}

#[test]
fn test_list_uses_today_without_a_quarter() -> Result<()> {
    let today = Quarter::new(2027, 1).context("a valid quarter")?;
    let list = FindingList::new(Check::default(), today, Vec::new());
    assert_eq!(list.quarter(), today);
    Ok(())
}

fn high_discount(before: Option<Decimal>) -> Cause {
    Cause::HighDiscount {
        condition: "W-1".to_owned(),
        supplier: "Acme".to_owned(),
        percent: Decimal::new(20, 2),
        before,
    }
}

#[test]
fn test_words_show_the_discount_before() {
    let title = |before| words(&finding(high_discount(before), &["W-1"])).title;
    assert_eq!(title(None), "W-1, Acme: new with 20%");
    let before = Some(Decimal::new(2, 2));
    assert_eq!(title(before), "W-1, Acme: 2% is now 20%");
}

#[test]
fn test_list_moves_a_confirmed_discount() -> Result<()> {
    let check = Check {
        findings: vec![finding(high_discount(None), &["W-1"])],
        ..Check::default()
    };
    let today = Quarter::new(2027, 1).context("a valid quarter")?;
    let mut list = FindingList::new(check, today, Vec::new());
    assert_eq!(
        list.discount(0),
        Some(("W-1".to_owned(), Decimal::new(20, 2)))
    );
    assert_eq!(list.shown(FindingTab::Unusual), [0]);
    list.set_confirmed(0, true);
    assert_eq!(list.shown(FindingTab::Accepted), [0]);
    list.set_confirmed(0, false);
    assert_eq!(list.shown(FindingTab::Unusual), [0]);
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
        Cause::SameNumber {
            condition: supplier(),
        },
        Cause::LevelOrder {
            supplier: supplier(),
        },
        Cause::SameStart {
            supplier: supplier(),
        },
        high_discount(None),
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
