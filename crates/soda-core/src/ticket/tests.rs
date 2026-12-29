use std::collections::BTreeSet;

use anyhow::{Context, Result};
use proptest::prelude::*;

use super::*;
use crate::{entry::EntryCell, layout::test_support::Cells};

const HEAD: [&str; 20] = [
    "Key",
    "Summary",
    "Issue Type",
    "Status",
    "Supplier (CCH)",
    "Post Process",
    "SODA",
    "Purchaser",
    "Value",
    "signed?",
    "SODA/MR relevant",
    "Date",
    "Comment",
    "Date Checked\r\n(newest)",
    "Comment/Finding",
    "Date Checked\r\n(newest)",
    "Comment/Finding",
    "Date",
    "Response",
    "TO DO",
];

/// A line with its key and what was typed from "signed?" on.
fn line<'a>(key: &'a str, typed: [&'a str; 10]) -> Vec<&'a str> {
    let mut line = vec![key, "Renewal", "", "Closed", "Acme", "", "", "", ""];
    line.extend(typed);
    line
}

const NOTHING: [&str; 10] = [""; 10];

/// What was typed when rows were entered.
fn entered(day: &str) -> [&str; 10] {
    ["yes", "yes", day, "", "", "", "", "", "", ""]
}

fn sheet(name: &str, lines: &[Vec<&str>]) -> Result<Overview> {
    let names = [&[""; 13][..], &["Ann", "", "Bob"]].concat();
    let mut rows: Vec<&[&str]> = vec![&["Extract"], &[], &names, &HEAD];
    rows.extend(lines.iter().map(Vec::as_slice));
    Ok(read_overview(name, &Cells::new(1, &rows))?)
}

fn check(day: u32, finding: &str) -> TicketCheck {
    TicketCheck {
        day: Some(day),
        finding: finding.to_owned(),
    }
}

#[test]
fn test_ticket_number_is_the_end_of_its_key() {
    assert_eq!(ticket_number(" ABC-120 "), Some(120));
    for key in ["ABC", "ABC-", "-5", "ABC-1a", "ABC-+1", ""] {
        assert_eq!(ticket_number(key), None, "{key}");
    }
}

#[test]
fn test_stage_follows_the_status() {
    for (status, stage) in [
        ("Approved Contract", Stage::Approved),
        ("Post Process", Stage::Signed),
        ("closed ", Stage::Closed),
        ("Legal Check", Stage::Early),
        ("Something new", Stage::Early),
    ] {
        let ticket = ExportedTicket {
            status: status.to_owned(),
            ..ExportedTicket::default()
        };
        assert_eq!(ticket.stage(), stage, "{status}");
    }
}

#[test]
fn test_finding_is_what_does_not_say_that_all_is_good() {
    for text in [
        "",
        "AB: checked - all correct",
        "AB: All good",
        "AB: checked in the book 2025 & 2026 - correct",
    ] {
        assert!(!check(1, text).has_finding(), "{text}");
    }
    for text in [
        "0.4% should be deleted",
        "level 7 = 3%? - correct",
        "ticket ABC-12 - correct",
        "is this correct?",
        "not correct",
        "incorrect",
    ] {
        assert!(check(1, text).has_finding(), "{text}");
    }
}

#[test]
fn test_read_ticket_export_skips_lines_without_a_ticket() -> Result<()> {
    let line = |key| [key, "Renewal", "Kind", "Closed", "Acme", "Post", "Step"];
    let head = HEAD.get(..7).context("no headers")?;
    let grid = Cells::new(1, &[head, &line("ABC-2"), &line(""), &line("ABC-1")]);
    let tickets = read_ticket_export(&grid)?;
    let keys: Vec<_> = tickets.iter().map(|ticket| ticket.key.as_str()).collect();
    assert_eq!(keys, ["ABC-2", "ABC-1"]);
    let first = tickets.first().context("no ticket")?;
    assert_eq!(
        [
            &first.kind,
            &first.status,
            &first.supplier,
            &first.post_process,
            &first.step
        ],
        ["Kind", "Closed", "Acme", "Post", "Step"]
    );
    assert!(read_ticket_export(&Cells::new(1, &[&["Key"]])).is_err());
    let few = Cells::new(1, &[&["Key", "Status"]]);
    assert!(read_ticket_export(&few).is_err());
    Ok(())
}

#[test]
fn test_read_ticket_rows_tells_drafts_from_signed_rows() -> Result<()> {
    let head = [
        "Link to CCH",
        "Condition ID",
        "Supplier (manual)",
        "Description (on JV)",
        "JV SIGNED",
        "estimation",
        "Leading Purchaser",
    ];
    let grid = Cells::new(
        3,
        &[
            &head,
            &["ABC-1", "WKZ-9001", "Acme", "Data", "yes", "10.5", "EM"],
            &["ABC-1", "Temp-0001", "Acme", "Shelf", "no", "#N/A", "EM"],
            &["", "WKZ-9002", "Acme", "Other", "yes", "1", "EM"],
        ],
    );
    let rows = read_ticket_rows(&grid)?;
    let found: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row.row,
                row.id.as_str(),
                row.is_signed,
                row.value.to_string(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (4, "WKZ-9001", true, "10.5".to_owned()),
            (5, "Temp-0001", false, "0".to_owned())
        ]
    );
    assert_eq!(rows.first().map(|row| row.purchaser.as_str()), Some("EM"));
    Ok(())
}

#[test]
fn test_read_overview_knows_dates_as_texts_and_both_checks() -> Result<()> {
    let typed = [
        "yes",
        "yes",
        "9/30/2026",
        "note",
        "46023",
        "",
        "31.12.2026",
        "wrong",
        "46024",
        "fixed",
    ];
    let odd = ["", "no", "", "", "soon", "all good", "", "", "", ""];
    let own = sheet("26-Q3", &[line("ABC-1", typed), line("ABC-2", odd)])?;
    assert_eq!(own.checkers, ["Ann", "Bob"]);
    let tickets = tickets_of(&[own]);
    let (notes, _) = tickets.get("ABC-1").context("no ticket")?;
    let expected = TicketNotes {
        relevant: Some(true),
        entered: Some(20_726),
        comment: "note".to_owned(),
        checks: [Some(check(20_454, "")), Some(check(20_818, "wrong"))],
        response: "fixed".to_owned(),
        responded: Some(20_455),
        ..TicketNotes::default()
    };
    assert_eq!(notes, &expected);
    let (notes, _) = tickets.get("ABC-2").context("no ticket")?;
    assert_eq!(notes.relevant, Some(false));
    let [Some(first), None] = &notes.checks else {
        anyhow::bail!("{notes:?}");
    };
    assert_eq!((first.day, first.finding.as_str()), (None, "soon all good"));
    Ok(())
}

#[test]
fn test_read_overview_needs_its_columns() {
    let head = |count: usize| HEAD.iter().take(count).copied().collect::<Vec<_>>();
    for count in [2, 10, 12, 13, 15, 17, 18] {
        let own = head(count);
        assert!(
            read_overview("x", &Cells::new(1, &[&own])).is_err(),
            "{count}"
        );
    }
}

#[test]
fn test_take_over_leaves_out_lines_that_were_not_cleared() -> Result<()> {
    let old = sheet(
        "26-Q3",
        &[
            line("ABC-1", entered("46289")),
            line("ABC-2", entered("46290")),
            line("ABC-3", NOTHING),
        ],
    )?;
    // The first ticket is gone, so the others moved up.
    let mut own = entered("46380");
    own[3] = "mine";
    let new = sheet(
        "26-Q4",
        &[
            line("ABC-2", entered("46289")),
            line("ABC-4", entered("46290")),
            line("ABC-5", own),
        ],
    )?;
    let taken = take_over(&[new, old]);
    assert_eq!(taken.last, Some(5));
    let days: Vec<_> = taken
        .tickets
        .iter()
        .map(|(key, notes)| (key.as_str(), notes.entered))
        .collect();
    let expected = [
        ("ABC-1", Some(20_720)),
        ("ABC-2", Some(20_721)),
        ("ABC-4", None),
        ("ABC-5", Some(20_811)),
    ];
    assert_eq!(days, expected);
    Ok(())
}

#[test]
fn test_take_over_lets_checked_tickets_of_earlier_quarters_go() -> Result<()> {
    let mut checked = entered("46289");
    checked[4] = "46290";
    let old = sheet("26-Q2", &[line("ABC-1", checked), line("ABC-2", checked)])?;
    let new = sheet("26-Q3", &[line("ABC-3", NOTHING), line("ABC-2", NOTHING)])?;
    let taken = take_over(&[old, new]);
    let keys: Vec<_> = taken.tickets.keys().map(String::as_str).collect();
    assert_eq!(keys, ["ABC-2", "ABC-3"]);
    assert!(
        taken
            .tickets
            .get("ABC-2")
            .is_some_and(TicketNotes::is_checked)
    );
    Ok(())
}

#[test]
fn test_merge_checks_never_replaces_one() {
    let mut notes = TicketNotes {
        checks: [Some(check(5, "good")), None],
        ..TicketNotes::default()
    };
    let read = [Some(check(5, "good")), Some(check(6, "wrong"))];
    assert_eq!(notes.merge_checks(&read), []);
    assert_eq!(notes.checks, read);
    assert_eq!(notes.merge_checks(&[Some(check(7, "good")), None]), [0]);
    assert_eq!(notes.checks, read);
}

fn facts(notes: &TicketNotes, stage: Stage, signed: usize, drafts: usize) -> TicketFacts<'_> {
    TicketFacts {
        stage: Some(stage),
        notes,
        signed,
        drafts,
        decided: 0,
        planned: 0,
    }
}

#[test]
fn test_todo_follows_the_status_and_the_rows() {
    let notes = TicketNotes::default();
    for (stage, signed, drafts, todo) in [
        (Stage::Early, 0, 0, Todo::TooEarly),
        (Stage::Early, 0, 1, Todo::AwaitSignature),
        (Stage::Early, 1, 0, Todo::Check),
        (Stage::Approved, 0, 0, Todo::EnterDraft),
        (Stage::Approved, 0, 2, Todo::AwaitSignature),
        (Stage::Signed, 0, 0, Todo::EnterSigned),
        (Stage::Signed, 0, 1, Todo::NowSigned),
        (Stage::Signed, 1, 1, Todo::NowSigned),
        (Stage::Signed, 1, 0, Todo::Check),
        (Stage::Closed, 0, 0, Todo::SignedOrCancelled),
        (Stage::Closed, 0, 1, Todo::SignedOrCancelled),
        (Stage::Closed, 1, 1, Todo::NowSigned),
        (Stage::Closed, 1, 0, Todo::Check),
    ] {
        let found = facts(&notes, stage, signed, drafts).todo();
        assert_eq!(found, todo, "{stage:?} {signed} {drafts}");
    }
    let unknown = TicketFacts {
        stage: None,
        ..facts(&notes, Stage::Early, 0, 0)
    };
    assert_eq!(unknown.todo(), Todo::TooEarly);
}

#[test]
fn test_todo_follows_what_the_user_said() {
    let closed = |cancelled, drafts| {
        let notes = TicketNotes {
            cancelled: Some(cancelled),
            ..TicketNotes::default()
        };
        facts(&notes, Stage::Closed, 0, drafts).todo()
    };
    assert_eq!(closed(true, 1), Todo::DeleteDrafts);
    assert_eq!(closed(true, 0), Todo::Done(Finished::Cancelled));
    assert_eq!(closed(false, 1), Todo::NowSigned);
    assert_eq!(closed(false, 0), Todo::EnterSigned);
    let notes = TicketNotes {
        relevant: Some(false),
        ..TicketNotes::default()
    };
    let todo = facts(&notes, Stage::Signed, 0, 0).todo();
    assert_eq!(todo, Todo::Done(Finished::NoEntry(None)));
}

#[test]
fn test_todo_ends_without_a_check_if_there_is_nothing_to_enter() {
    for reason in NoEntry::ALL {
        let mut notes = TicketNotes::default();
        notes.set_no_entry(Some(reason), 7);
        assert_eq!(notes.entered, Some(7));
        assert_eq!(notes.relevant, Some(false));
        let done = Todo::Done(Finished::NoEntry(Some(reason)));
        for stage in [Stage::Early, Stage::Approved, Stage::Signed, Stage::Closed] {
            let own = facts(&notes, stage, 0, 0);
            assert_eq!(own.todo(), done);
            // Rows must not be hidden by it.
            assert_eq!(facts(&notes, stage, 1, 0).todo(), Todo::HasRows);
            assert_eq!(facts(&notes, stage, 0, 1).todo(), Todo::HasRows);
            assert_eq!(TicketFacts { planned: 1, ..own }.todo(), Todo::HasRows);
        }
        notes.set_no_entry(None, 8);
        assert_eq!(notes, TicketNotes::default());
        // Rows that were found keep their day.
        notes.had_rows = Some(true);
        notes.entered = Some(5);
        let before = notes.clone();
        notes.set_no_entry(Some(reason), 7);
        assert_eq!(notes.entered, Some(5));
        notes.set_no_entry(None, 8);
        assert_eq!(notes, before);
        assert_eq!(NoEntry::from_code(reason.code()), Some(reason));
    }
    assert_eq!(NoEntry::from_code("other"), None);
}

#[test]
fn test_colleagues_see_why_nothing_was_entered() {
    let ticket = ExportedTicket::default();
    let texts = |comment: &str| {
        let mut notes = TicketNotes {
            comment: comment.to_owned(),
            ..TicketNotes::default()
        };
        notes.set_no_entry(Some(NoEntry::OtherContract), 7);
        let line = OverviewTicket {
            ticket: &ticket,
            notes: &notes,
            rows: &[],
            purchaser: "",
            step: "",
        };
        let rows = overview_rows(&[line], &TicketLinks::default());
        let cells = rows.first().map(|row| row.iter().map(ToString::to_string));
        let cells: Vec<String> = cells.into_iter().flatten().collect();
        (cells.get(10).cloned(), cells.get(12).cloned())
    };
    let own = |comment: &str| (Some("no".to_owned()), Some(comment.to_owned()));
    assert_eq!(texts(""), own("Not a condition agreement"));
    assert_eq!(texts("legal"), own("Not a condition agreement: legal"));
}

#[test]
fn test_todo_waits_for_what_the_app_already_has() {
    let notes = TicketNotes::default();
    let own = facts(&notes, Stage::Signed, 0, 2);
    assert_eq!(TicketFacts { decided: 1, ..own }.todo(), Todo::NowSigned);
    assert_eq!(TicketFacts { decided: 2, ..own }.todo(), Todo::Transfer);
    let own = facts(&notes, Stage::Approved, 0, 0);
    assert_eq!(TicketFacts { planned: 1, ..own }.todo(), Todo::Transfer);
}

#[test]
fn test_todo_ends_with_a_check_whose_finding_is_answered() {
    let mut notes = TicketNotes {
        checks: [None, Some(check(1, "wrong"))],
        ..TicketNotes::default()
    };
    assert_eq!(facts(&notes, Stage::Signed, 1, 0).todo(), Todo::Answer);
    notes.response = "fixed".to_owned();
    let done = Todo::Done(Finished::Checked);
    assert_eq!(facts(&notes, Stage::Signed, 1, 0).todo(), done);
    // Its rows belong to a later ticket now.
    assert_eq!(facts(&notes, Stage::Closed, 0, 0).todo(), done);
    assert_eq!(facts(&notes, Stage::Signed, 1, 1).todo(), Todo::NowSigned);
}

fn a_check() -> impl Strategy<Value = Option<TicketCheck>> {
    let days = prop::option::of(1_u32..40_000);
    let own =
        (days, "([a-z][a-z ]{0,8}[a-z])?").prop_map(|(day, finding)| TicketCheck { day, finding });
    prop::option::of(own.prop_filter("nothing was written", |own| {
        own.day.is_some() || !own.finding.is_empty()
    }))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_written_sheet_is_read_back_the_same(
        checks in prop::collection::vec((a_check(), a_check()), 1..6),
        days in prop::collection::vec(prop::option::of(1_u32..40_000), 6),
        comment in "([a-z]{1,9})?",
    ) {
        let tickets: Vec<_> = (1..).zip(checks.into_iter().zip(days)).map(
            |(number, ((first, second), entered))| {
                let ticket = ExportedTicket {
                    key: format!("ABC-{number}"),
                    ..ExportedTicket::default()
                };
                let notes = TicketNotes {
                    relevant: Some(number % 2 == 0),
                    entered,
                    comment: comment.clone(),
                    checks: [first, second],
                    response: comment.clone(),
                    responded: entered,
                    ..TicketNotes::default()
                };
                (ticket, notes)
            }
        ).collect();
        let lines: Vec<_> = tickets.iter().map(|(ticket, notes)| OverviewTicket {
            ticket,
            notes,
            rows: &[],
            purchaser: "",
            step: "",
        }).collect();
        let rows = overview_rows(&lines, &TicketLinks::default());
        prop_assert!(rows.iter().all(|row| row.len() == OVERVIEW_HEAD.len()));
        let cells: Vec<Vec<String>> = rows.iter().map(|row| {
            row.iter().map(|cell| match cell {
                EntryCell::Day(day) => (day + 25_569).to_string(),
                EntryCell::Empty => String::new(),
                cell => cell.to_string(),
            }).collect()
        }).collect();
        let cells: Vec<Vec<&str>> =
            cells.iter().map(|row| row.iter().map(String::as_str).collect()).collect();
        let mut grid: Vec<&[&str]> = vec![&OVERVIEW_HEAD];
        grid.extend(cells.iter().map(Vec::as_slice));
        let read = read_overview("26-Q4", &Cells::new(4, &grid))
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let read = tickets_of(&[read]);
        for (ticket, notes) in &tickets {
            prop_assert_eq!(read.get(&ticket.key).map(|(own, _)| own), Some(notes));
        }
    }

    #[test]
    fn test_take_over_keeps_every_ticket_of_the_newest_sheet(
        old in prop::collection::vec((1_u32..30, 0_u32..4), 0..12),
        new in prop::collection::vec((1_u32..30, 0_u32..4), 0..12),
    ) {
        let own = |lines: &[(u32, u32)]| -> Vec<(String, String)> {
            let text = |day: u32| if day == 0 { String::new() } else { (46_000 + day).to_string() };
            lines.iter().map(|(key, day)| (format!("ABC-{key}"), text(*day))).collect()
        };
        let read = |name: &str, lines: &[(String, String)]| {
            let lines: Vec<_> = lines.iter().map(|(key, day)| {
                line(key, if day.is_empty() { NOTHING } else { entered(day) })
            }).collect();
            sheet(name, &lines).map_err(|error| TestCaseError::fail(error.to_string()))
        };
        let (old, new) = (own(&old), own(&new));
        let taken = take_over(&[read("26-Q3", &old)?, read("26-Q4", &new)?]);
        let keys: BTreeSet<&str> = taken.tickets.keys().map(String::as_str).collect();
        for (key, _) in &new {
            prop_assert!(keys.contains(key.as_str()));
        }
        // Nothing that was entered and not checked gets lost.
        for (key, _) in old.iter().filter(|(_, day)| !day.is_empty()) {
            prop_assert!(taken.tickets.get(key).is_some_and(|notes| notes.entered.is_some()));
        }
    }
}
