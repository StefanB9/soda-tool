use std::slice::from_ref;

use anyhow::{Context, Result};
use soda_core::{EntryCell, NoEntry, take_over, tickets_of};
use soda_store::Store;

use super::{files::*, test_support::*, *};
use crate::book::test_support::TempDir;

fn check(day: u32, finding: &str) -> TicketCheck {
    TicketCheck {
        day: Some(day),
        finding: finding.to_owned(),
    }
}

/// The app's tickets next to a workbook with these rows.
fn opened(dir: &TempDir, rows: &[[&str; 4]]) -> Result<(Store, TicketList, EntryList)> {
    let mut store = Store::in_memory()?;
    let export = read_export(&dir.file("export.xlsx", &export_file()?)?)?;
    let tracking = read_tracking(&dir.file("tracking.xlsx", &tracking_file()?)?)?;
    store.save_ticket_export("export.xlsx", 20_690, &export)?;
    let taken = take_over(&tracking.overviews);
    let names = ["Ann".to_owned(), String::new()];
    store.take_over_tickets(&taken, &names, &tracking.purchasers)?;
    let book = open_tickets(&dir.file("book.xlsx", &ticket_file(rows)?)?)?;
    let entries = EntryList::open(book.entries.clone(), &mut store)?;
    let list = TicketList::new(store.tickets()?, vec![book]);
    Ok((store, list, entries))
}

fn steps(list: &TicketList, entries: &EntryList) -> Vec<(String, Todo)> {
    let tickets = list.tickets(from_ref(entries)).into_iter();
    tickets.map(|own| (own.key.to_owned(), own.todo)).collect()
}

#[test]
fn test_list_knows_the_next_step_of_each_ticket() -> Result<()> {
    let dir = TempDir::new("ticket-steps")?;
    let (_, list, entries) = opened(&dir, &ROWS)?;
    let expected = [
        ("ABC-1", Todo::Check),
        ("ABC-2", Todo::NowSigned),
        ("ABC-3", Todo::SignedOrCancelled),
        ("ABC-4", Todo::EnterDraft),
        ("ABC-6", Todo::TooEarly),
    ];
    let expected = expected.map(|(key, todo)| (key.to_owned(), todo));
    assert_eq!(steps(&list, &entries), expected);
    let ticket = list
        .ticket("ABC-1", from_ref(&entries))
        .context("no ticket")?;
    assert_eq!(list.purchaser(&ticket), "Eve");
    assert_eq!(
        (list.checker(0), list.checker(1)),
        ("Ann".into(), "Colleague 2".into())
    );
    assert_eq!(list.exported("5"), Some("ABC-5"));
    assert_eq!(list.exported(" ABC-5 "), Some("ABC-5"));
    assert_eq!(list.exported("77"), None);
    Ok(())
}

#[test]
fn test_list_notes_the_day_only_for_rows_that_came_later() -> Result<()> {
    let dir = TempDir::new("ticket-days")?;
    let (mut store, mut list, _) = opened(&dir, &ROWS)?;
    let first = list.seen(20_700);
    assert_eq!(first.len(), 5, "every ticket is looked at once");
    let later = |seen: &[(String, TicketNotes)], key: &str| {
        let own = seen.iter().find(|(own, _)| own == key);
        own.and_then(|(_, notes)| notes.entered)
    };
    assert_eq!(later(&first, "ABC-2"), None, "nobody knows when");
    let save = |store: &mut Store, seen: &[(String, TicketNotes)]| -> Result<SavedTickets> {
        store.save_tickets(seen.iter().map(|(key, notes)| (key.as_str(), notes)))?;
        store.tickets()
    };
    list.set_saved(save(&mut store, &first)?);
    assert_eq!(list.seen(20_700), []);
    let mut rows = ROWS.to_vec();
    rows.push(["ABC-4", "Temp-0002", "Shelf", "no"]);
    let book = open_tickets(&dir.file("later.xlsx", &ticket_file(&rows)?)?)?;
    let list = TicketList::new(store.tickets()?, vec![book]);
    let seen = list.seen(20_710);
    assert_eq!(seen.len(), 1);
    assert_eq!(later(&seen, "ABC-4"), Some(20_710));
    Ok(())
}

#[test]
fn test_draft_of_a_ticket_has_its_key_and_supplier() -> Result<()> {
    let dir = TempDir::new("ticket-draft")?;
    let (_, list, entries) = opened(&dir, &ROWS)?;
    let get = |key: &str| {
        let draft = list.draft(key, &entries)?;
        let fields = [EntryField::Ticket, EntryField::Supplier, EntryField::Signed];
        Some(fields.map(|field| draft.get(field).unwrap_or_default().to_owned()))
    };
    let expected = |own: [&str; 3]| Some(own.map(str::to_owned));
    assert_eq!(get("ABC-4"), expected(["ABC-4", "Acme", "no"]));
    assert_eq!(
        get("ABC-3"),
        expected(["ABC-3", "Acme", "yes"]),
        "that of its rows"
    );
    Ok(())
}

#[test]
fn test_file_for_the_colleagues_comes_back_with_their_checks() -> Result<()> {
    let dir = TempDir::new("ticket-file")?;
    let (mut store, mut list, entries) = opened(&dir, &ROWS)?;
    let quarter = Quarter::new(2026, 3).context("Q3")?;
    let mut done = TicketNotes {
        checks: [Some(check(20_600, "all good")), None],
        ..TicketNotes::default()
    };
    store.save_tickets([("ABC-5", &done)])?;
    list.set_saved(store.tickets()?);
    assert_eq!(
        list.for_overview(from_ref(&entries), quarter).len(),
        5,
        "Q2 is over"
    );
    done.checks = [Some(check(20_700, "all good")), None];
    store.save_tickets([("ABC-5", &done)])?;
    list.set_saved(store.tickets()?);
    let order = |list: &TicketList| OverviewOrder {
        lines: list.overview(from_ref(&entries), quarter),
        checkers: list.saved().checkers.clone(),
        quarter,
        exported: Some(20_690),
    };
    let mut own = order(&list);
    assert_eq!(own.lines.len(), 6);
    let bytes = overview_bytes(&own)?;
    let folder = dir.file("x", b"")?;
    let folder = folder.parent().context("no folder")?;
    let written = soda_excel::Workbook::open(bytes.clone())?;
    let cells = written.cells("OVERVIEW 26-Q3")?;
    let first = cells.get("A5".parse()?).context("no ticket")?;
    assert_eq!(
        first.formula,
        Some(soda_excel::StoredFormula::Own(
            r#"HYPERLINK("https://tickets.example/ABC-1","ABC-1")"#.to_owned()
        ))
    );
    let path = write_overview(quarter, 20_700, &bytes, folder)?;
    let name = path.file_name().and_then(|name| name.to_str());
    assert_eq!(name, Some("Tickets_2026-Q3_2026-09-04.xlsx"));
    let read = read_tracking(&path)?;
    let (changed, conflicts) = list.read_checks(&tickets_of(&read.overviews));
    assert_eq!(
        (changed, conflicts),
        (vec![], vec![]),
        "nothing was checked"
    );

    // A colleague checks two tickets, one of them differently.
    for (place, day, finding) in [(0, 20_701, "wrong share"), (4, 20_702, "wrong")] {
        let line = own.lines.get_mut(place).context("no line")?;
        let cells = line.iter_mut().skip(13);
        for (cell, new) in cells.zip([EntryCell::Day(day), EntryCell::Text(finding.into())]) {
            *cell = new;
        }
    }
    let path = dir.file("checked.xlsx", &overview_bytes(&own)?)?;
    let read = read_tracking(&path)?;
    let (changed, conflicts) = list.read_checks(&tickets_of(&read.overviews));
    let [(key, notes)] = changed.as_slice() else {
        anyhow::bail!("{changed:?}");
    };
    assert_eq!(key, "ABC-1");
    assert_eq!(notes.checks, [Some(check(20_701, "wrong share")), None]);
    let expected = Conflict {
        key: "ABC-5".to_owned(),
        place: 0,
        read: check(20_702, "wrong"),
    };
    assert_eq!(conflicts, std::slice::from_ref(&expected));
    list.set_conflicts(conflicts);
    list.settle(&expected);
    assert_eq!(list.conflicts(), []);
    Ok(())
}

#[test]
fn test_other_files_are_refused_with_their_names() -> Result<()> {
    let dir = TempDir::new("ticket-other")?;
    let book = dir.file("book.xlsx", &ticket_file(&ROWS)?)?;
    let export = dir.file("export.xlsx", &export_file()?)?;
    for error in [
        read_export(&book).err(),
        read_tracking(&export).err(),
        open_tickets(&export).err(),
    ] {
        let text = format!("{:#}", error.context("it was accepted")?);
        assert!(text.contains(".xlsx"), "{text}");
    }
    Ok(())
}

#[test]
fn test_colleagues_see_tickets_without_entries_of_the_quarter() -> Result<()> {
    let dir = TempDir::new("ticket-no-entry")?;
    let (mut store, mut list, entries) = opened(&dir, &ROWS)?;
    let mut notes = TicketNotes::default();
    notes.set_no_entry(Some(NoEntry::Nothing), 20_700);
    store.save_tickets([("ABC-4", &notes)])?;
    list.set_saved(store.tickets()?);
    let lines = |quarter: u8| -> Result<Vec<Vec<String>>> {
        let quarter = Quarter::new(2026, quarter).context("no quarter")?;
        let lines = list.overview(from_ref(&entries), quarter).into_iter();
        let mut lines: Vec<Vec<String>> = lines
            .map(|line| line.iter().map(ToString::to_string).collect())
            .collect();
        lines.retain(|line| line.first().is_some_and(|key| key == "ABC-4"));
        Ok(lines)
    };
    let now = lines(3)?;
    let line = now.first().context("it is not in the file")?;
    let get = |column: usize| line.get(column).map(String::as_str);
    assert_eq!((get(10), get(12)), (Some("no"), Some("Nothing to enter")));
    assert_eq!(lines(4)?.len(), 0, "the quarter is over");
    Ok(())
}

#[test]
fn test_tickets_of_two_years_have_a_step_for_each() -> Result<()> {
    let dir = TempDir::new("ticket-years")?;
    let (mut store, _, _) = opened(&dir, &ROWS)?;
    let before = crate::entries::files::test_support::of_last_year(&ticket_file(&[
        ["ABC-1", "WKZ-9001", "Marketing", "yes"],
        ["ABC-4", "WKZ-9002", "Data", "yes"],
    ])?)?;
    let before = dir.file("last.xlsx", &before)?;
    let this = dir.file("this.xlsx", &ticket_file(&ROWS)?)?;
    // Their order does not matter.
    let books = open_all_tickets(&[this.clone(), before.clone()])?;
    let years: Vec<u16> = books.iter().map(|book| book.year).collect();
    assert_eq!(years, [2025, 2026]);
    let entries = books.iter().map(|book| book.entries.clone()).collect();
    let entries = EntryList::open_all(entries, &mut store)?;
    let mut list = TicketList::new(store.tickets()?, books);
    let seen = list.seen(20_700);
    store.save_tickets(seen.iter().map(|(key, notes)| (key.as_str(), notes)))?;
    list.set_saved(store.tickets()?);
    let text = |list: &TicketList, entries: &[EntryList], key: &str| {
        let ticket = list.ticket(key, entries);
        ticket.map(|ticket| (steps_text(&ticket.steps), ticket.count()))
    };
    let own = |text: &str, count| Some((text.to_owned(), count));
    let checked = "2025 and 2026: To be checked";
    assert_eq!(text(&list, &entries, "ABC-1"), own(checked, 2));
    let now = "2026: Draft is now signed";
    assert_eq!(text(&list, &entries, "ABC-2"), own(now, 1));
    let last_only = "2025: To be checked";
    assert_eq!(text(&list, &entries, "ABC-4"), own(last_only, 1));
    let quarter = Quarter::new(2026, 3).context("Q3")?;
    let lines = list.overview(&entries, quarter);
    let line = lines
        .iter()
        .find(|line| line.first().is_some_and(|key| key.to_string() == "ABC-4"));
    let todo = line.and_then(|line| line.last()).map(ToString::to_string);
    assert_eq!(todo.as_deref(), Some(last_only));

    // With one workbook the app says what is missing.
    let book = open_tickets(&this)?;
    let entries = [EntryList::open(book.entries.clone(), &mut store)?];
    let list = TicketList::new(store.tickets()?, vec![book]);
    let open = "Open SODA 2025 to go on";
    assert_eq!(text(&list, &entries, "ABC-4"), own(open, 0));

    let error = open_all_tickets(&[this.clone(), this]).err();
    let error = format!("{:#}", error.context("the same year was accepted")?);
    assert!(error.contains("both for 2026"), "{error}");
    Ok(())
}
