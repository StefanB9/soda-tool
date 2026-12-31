//! The next steps of tickets.

use super::{super::*, check};

fn rows(signed: usize, drafts: usize) -> YearFacts {
    YearFacts {
        year: 2026,
        signed,
        drafts,
        ..YearFacts::default()
    }
}

fn todo_of(notes: &TicketNotes, stage: Stage, own: YearFacts) -> Todo {
    let facts = TicketFacts {
        stage: Some(stage),
        notes,
        years: &[own],
    };
    let mut steps = facts.steps().into_iter();
    steps.next().map_or(Todo::TooEarly, |step| step.todo)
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
        let found = todo_of(&notes, stage, rows(signed, drafts));
        assert_eq!(found, todo, "{stage:?} {signed} {drafts}");
    }
    let unknown = TicketFacts {
        stage: None,
        notes: &notes,
        years: &[rows(0, 0)],
    };
    let alone = TicketStep {
        year: None,
        todo: Todo::TooEarly,
    };
    assert_eq!(unknown.steps(), [alone]);
}

#[test]
fn test_todo_follows_what_the_user_said() {
    let closed = |cancelled, drafts| {
        let notes = TicketNotes {
            cancelled: Some(cancelled),
            ..TicketNotes::default()
        };
        todo_of(&notes, Stage::Closed, rows(0, drafts))
    };
    assert_eq!(closed(true, 1), Todo::DeleteDrafts);
    assert_eq!(closed(true, 0), Todo::Done(Finished::Cancelled));
    assert_eq!(closed(false, 1), Todo::NowSigned);
    assert_eq!(closed(false, 0), Todo::EnterSigned);
    let notes = TicketNotes {
        relevant: Some(false),
        ..TicketNotes::default()
    };
    let todo = todo_of(&notes, Stage::Signed, rows(0, 0));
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
            assert_eq!(todo_of(&notes, stage, rows(0, 0)), done);
            // Rows must not be hidden by it.
            assert_eq!(todo_of(&notes, stage, rows(1, 0)), Todo::HasRows);
            assert_eq!(todo_of(&notes, stage, rows(0, 1)), Todo::HasRows);
            let planned = YearFacts {
                planned: 1,
                ..rows(0, 0)
            };
            assert_eq!(todo_of(&notes, stage, planned), Todo::HasRows);
        }
        notes.set_no_entry(None, 8);
        assert_eq!(notes, TicketNotes::default());
        // Rows that were found keep their day.
        notes.see_rows(2026, true, 5);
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
fn test_todo_waits_for_what_the_app_already_has() {
    let notes = TicketNotes::default();
    let own = rows(0, 2);
    let decided = |decided| YearFacts { decided, ..own };
    assert_eq!(todo_of(&notes, Stage::Signed, decided(1)), Todo::NowSigned);
    assert_eq!(todo_of(&notes, Stage::Signed, decided(2)), Todo::Transfer);
    let own = YearFacts {
        planned: 1,
        ..rows(0, 0)
    };
    assert_eq!(todo_of(&notes, Stage::Approved, own), Todo::Transfer);
}

#[test]
fn test_todo_ends_with_a_check_whose_finding_is_answered() {
    let mut notes = TicketNotes {
        checks: [None, Some(check(1, "wrong"))],
        ..TicketNotes::default()
    };
    assert_eq!(todo_of(&notes, Stage::Signed, rows(1, 0)), Todo::Answer);
    notes.response = "fixed".to_owned();
    let done = Todo::Done(Finished::Checked);
    assert_eq!(todo_of(&notes, Stage::Signed, rows(1, 0)), done);
    // Its rows belong to a later ticket now.
    assert_eq!(todo_of(&notes, Stage::Closed, rows(0, 0)), done);
    assert_eq!(todo_of(&notes, Stage::Signed, rows(1, 1)), Todo::NowSigned);
}

/// The steps of a signed ticket: the years with their signed rows.
fn steps(notes: &TicketNotes, years: &[(u16, usize)]) -> Vec<(Option<u16>, Todo)> {
    let years: Vec<_> = years
        .iter()
        .map(|(year, signed)| YearFacts {
            year: *year,
            ..rows(*signed, 0)
        })
        .collect();
    let facts = TicketFacts {
        stage: Some(Stage::Signed),
        notes,
        years: &years,
    };
    let steps = facts.steps().into_iter();
    steps.map(|step| (step.year, step.todo)).collect()
}

#[test]
fn test_what_can_be_done_comes_before_a_workbook_that_is_not_open() {
    let mut notes = TicketNotes::default();
    notes.see_rows(2025, true, 5);
    let draft = YearFacts {
        year: 2026,
        drafts: 1,
        ..YearFacts::default()
    };
    let facts = TicketFacts {
        stage: Some(Stage::Approved),
        notes: &notes,
        years: &[draft],
    };
    let todos: Vec<_> = facts.steps().iter().map(|step| step.todo).collect();
    assert_eq!(todos, [Todo::AwaitSignature, Todo::OpenWorkbook]);
}

#[test]
fn test_each_year_has_its_own_step() {
    let mut notes = TicketNotes::default();
    let enter = Todo::EnterSigned;
    assert_eq!(steps(&notes, &[(2025, 0), (2026, 0)]), [(None, enter)]);
    // Rows in one year do not ask for more in the other one.
    let one = [(2025, 1), (2026, 0)];
    assert_eq!(steps(&notes, &one), [(Some(2025), Todo::Check)]);
    notes.set_needed(&[2025, 2026], &[2025, 2026]);
    let both = [(Some(2026), enter), (Some(2025), Todo::Check)];
    assert_eq!(steps(&notes, &one), both);
    notes.see_rows(2025, true, 5);
    let open = Todo::OpenWorkbook;
    assert_eq!(
        steps(&notes, &[(2026, 0)]),
        [(Some(2026), enter), (Some(2025), open)]
    );
    notes.set_needed(&[2026], &[]);
    assert_eq!(steps(&notes, &[(2026, 0)]), [(Some(2025), open)]);
}

#[test]
fn test_closing_is_explained_by_a_signed_row_of_any_year() {
    let mut notes = TicketNotes::default();
    notes.set_needed(&[2026], &[2026]);
    let own = |year, signed| YearFacts {
        year,
        ..rows(signed, 0)
    };
    let facts = TicketFacts {
        stage: Some(Stage::Closed),
        notes: &notes,
        years: &[own(2025, 1), own(2026, 0)],
    };
    let first = facts.steps().first().map(|step| step.todo);
    assert_eq!(first, Some(Todo::EnterSigned));
}

#[test]
fn test_a_check_covers_the_years_entered_by_then() {
    let done = Todo::Done(Finished::Checked);
    let mut notes = TicketNotes::default();
    notes.see_rows(2025, false, 1);
    notes.see_rows(2026, false, 1);
    notes.see_rows(2025, true, 5);
    notes.checks = [Some(check(7, "all good")), None];
    let years = [(2025, 1), (2026, 0)];
    assert_eq!(steps(&notes, &years), [(Some(2025), done)]);
    // The other year was entered later.
    notes.see_rows(2026, true, 9);
    let years = [(2025, 1), (2026, 1)];
    let open = [(Some(2026), Todo::Check), (Some(2025), done)];
    assert_eq!(steps(&notes, &years), open);
    // Without its workbook as well.
    let open = [(Some(2026), Todo::OpenWorkbook), (Some(2025), done)];
    assert_eq!(steps(&notes, &[(2025, 1)]), open);
    notes.checks = [Some(check(7, "all good")), Some(check(9, "wrong"))];
    assert_eq!(steps(&notes, &years), [(None, Todo::Answer)]);
    notes.response = "fixed".to_owned();
    notes.responded = Some(10);
    let both = [(Some(2025), done), (Some(2026), done)];
    assert_eq!(steps(&notes, &years), both);
    // The answer was about an earlier one.
    notes.responded = Some(8);
    assert_eq!(steps(&notes, &years), [(None, Todo::Answer)]);
}

#[test]
fn test_a_finished_ticket_is_not_reopened_by_the_other_workbook() {
    let done = Todo::Done(Finished::Checked);
    let mut notes = TicketNotes {
        checks: [Some(check(7, "all good")), None],
        ..TicketNotes::default()
    };
    assert!(notes.see_rows(2026, true, 8));
    assert!(!notes.see_rows(2026, true, 9), "nothing is new");
    notes.see_rows(2025, false, 9);
    let none = [(2025, 0), (2026, 1)];
    assert_eq!(steps(&notes, &none), [(Some(2026), done)]);
    // Rows that were there from the start.
    let mut other = notes.clone();
    other.years.remove(&2025);
    other.see_rows(2025, true, 9);
    let both = [(Some(2025), done), (Some(2026), done)];
    assert_eq!(steps(&other, &[(2025, 1), (2026, 1)]), both);
    // Another ticket took over its rows.
    notes.set_needed(&[2026], &[2026]);
    notes.see_rows(2026, false, 10);
    assert_eq!(steps(&notes, &[(2025, 0), (2026, 0)]), [(None, done)]);
    // The user says that a year is missing.
    notes.set_needed(&[2025], &[2025]);
    let open = [(Some(2025), Todo::EnterSigned)];
    assert_eq!(steps(&notes, &[(2025, 0), (2026, 0)]), open);
}
