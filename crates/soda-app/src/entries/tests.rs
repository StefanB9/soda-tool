mod pasted;
mod replaced;
mod years;

use anyhow::{Context, Result};
use soda_core::{EntryCell, EntryField, Postings, Quarter, SapInvoiced};

use super::{
    files::{
        EntryOrder, entry_bytes,
        test_support::{draft_workbook, status_workbook},
        write_entries,
    },
    *,
};
use crate::{
    book::test_support::TempDir,
    contracts::files::{open_contracts, test_support::pages},
};

const ROWS: [[&str; 3]; 2] = [
    ["WKZ-9001", "Marketing", "0.09"],
    ["WKZ-9002", "Data", "0.03"],
];

fn book(name: &str, rows: &[[&str; 3]]) -> Result<Result<EntryBook, String>> {
    drafts_book(name, rows, &[])
}

fn drafts_book(
    name: &str,
    rows: &[[&str; 3]],
    drafts: &[[&str; 3]],
) -> Result<Result<EntryBook, String>> {
    let dir = TempDir::new(name)?;
    let path = dir.file("book.xlsx", &draft_workbook(rows, drafts)?)?;
    Ok(open_contracts(std::slice::from_ref(&path), &[], pages)?.entries)
}

/// The same with the status of each row.
fn status_book(
    name: &str,
    rows: &[[&str; 4]],
    drafts: &[[&str; 3]],
) -> Result<Result<EntryBook, String>> {
    let dir = TempDir::new(name)?;
    let path = dir.file("book.xlsx", &status_workbook(rows, drafts)?)?;
    Ok(open_contracts(std::slice::from_ref(&path), &[], pages)?.entries)
}

/// Postings of 2026 for the first row and another number.
pub(crate) fn postings() -> Result<SapFile> {
    Ok(SapFile {
        name: "sap.xlsx".to_owned(),
        postings: Postings {
            last_day: 20_600,
            invoiced: vec![SapInvoiced {
                condition: "WKZ-9001".to_owned(),
                quarter: Quarter::new(2026, 1).context("Q1")?,
                day: 20_540,
                currency: "EUR".to_owned(),
                amount: Decimal::ONE,
                euros: Decimal::ONE,
            }],
            // Nothing is free just below the workbook's numbers.
            numbers: (8_990..=9_001)
                .chain([9_003])
                .map(|number| format!("WKZ-{number}"))
                .collect(),
            ..Postings::default()
        },
    })
}

/// A complete draft of Acme without a number.
fn draft(list: &EntryList) -> Result<EntryDraft> {
    let book = list.book().map_err(|error| anyhow::anyhow!("{error}"))?;
    let mut draft = book.empty_draft("Acme");
    for (field, text) in [
        (EntryField::Description, "Shelf"),
        (EntryField::Grants, "2%"),
        (EntryField::Invoicing, "quarterly"),
        (EntryField::Kind, "Service"),
        (EntryField::Validity, "permanent"),
        (EntryField::ContractYear, "2026"),
        (EntryField::From, "01.01.2026"),
        (EntryField::Until, "31.12.2026"),
        (EntryField::Source, "Supplier Report"),
        (EntryField::Identifier, "Total"),
    ] {
        draft.set(field, text);
    }
    Ok(draft)
}

fn only(list: &EntryList) -> Result<&SavedEntry> {
    list.saved.entries.first().context("no entry")
}

#[test]
fn test_entry_list_follows_a_row_into_the_workbook() -> Result<()> {
    let mut store = Store::in_memory()?;
    store.save_sap(&postings()?)?;
    let mut list = EntryList::open(book("entry-list", &ROWS)?, &mut store)?;
    let mut drafts = [draft(&list)?];
    list.fill_numbers(&mut drafts, None);
    // 9003 is only in SAP.
    assert_eq!(drafts[0].get(EntryField::Number), Some("WKZ-9004"));
    drafts[0].clear(EntryField::Kind);
    let id = store.add_entry(2026, "", &drafts[0])?;
    list.set_saved(store.entries(2026)?);
    assert_eq!(list.status(only(&list)?), EntryStatus::Unfinished(1));
    store.save_entry_fields(id, &[(EntryField::Kind, Some("Service"))])?;
    list.set_saved(store.entries(2026)?);
    assert_eq!(list.status(only(&list)?), EntryStatus::Unconfirmed);
    assert_eq!(list.ready().len(), 0);
    store.confirm_entry(id)?;
    list.set_saved(store.entries(2026)?);
    assert_eq!(list.status(only(&list)?), EntryStatus::Ready);
    // Its own number counts for others, but not for itself.
    let mut second = [draft(&list)?];
    list.fill_numbers(&mut second, None);
    assert_eq!(second[0].get(EntryField::Number), Some("WKZ-9005"));
    list.fill_numbers(&mut { second.clone() }, Some(id));
    store.entries_written(&[(id, Vec::new())], "a.xlsx", 20_700)?;
    list.set_saved(store.entries(2026)?);
    assert_eq!(list.status(only(&list)?), EntryStatus::Written);
    let mut rows = ROWS.to_vec();
    rows.push(["WKZ-9004", "Shelf", "0.02"]);
    let list = EntryList::open(book("entry-list-after", &rows)?, &mut store)?;
    assert_eq!(list.status(only(&list)?), EntryStatus::InWorkbook);
    Ok(())
}

#[test]
fn test_entry_list_keeps_a_new_suppliers_numbers_together() -> Result<()> {
    let mut store = Store::in_memory()?;
    let mut sap = postings()?;
    let used = (1..=8_980).chain([8_982]);
    let used = used.map(|number| format!("WKZ-{number:04}"));
    sap.postings.numbers.extend(used);
    store.save_sap(&sap)?;
    let mut list = EntryList::open(book("entry-list-new", &ROWS)?, &mut store)?;
    let mut new = draft(&list)?;
    new.set(EntryField::Supplier, "Dune");
    let mut both = [new.clone(), new.clone()];
    list.fill_numbers(&mut both, None);
    let numbers = both.each_ref().map(|one| one.get(EntryField::Number));
    assert_eq!(numbers, ["WKZ-8983", "WKZ-8984"].map(Some));
    for one in &both {
        store.add_entry(2026, "", one)?;
    }
    list.set_saved(store.entries(2026)?);
    let mut third = [new];
    list.fill_numbers(&mut third, None);
    // 8981 is the first free one, but 8985 follows the others.
    assert_eq!(third[0].get(EntryField::Number), Some("WKZ-8985"));
    Ok(())
}

#[test]
fn test_entry_list_needs_the_postings_for_numbers() -> Result<()> {
    let mut store = Store::in_memory()?;
    let list = EntryList::open(book("entry-list-sap", &ROWS)?, &mut store)?;
    let missing = list.no_numbers().context("numbers without postings")?;
    let mut drafts = [draft(&list)?];
    list.fill_numbers(&mut drafts, None);
    assert_eq!(drafts[0].get(EntryField::Number), None);
    let mut old = postings()?;
    old.postings.numbers.clear();
    store.save_sap(&old)?;
    let list = EntryList::open(book("entry-list-old", &ROWS)?, &mut store)?;
    assert_ne!(
        list.no_numbers().context("numbers of old postings")?,
        missing
    );
    Ok(())
}

/// A row's terms with this share, entered under its number.
fn over(list: &EntryList, number: &str, name: &str) -> Result<EntryDraft> {
    let mut own = draft(list)?;
    own.set(EntryField::Number, number);
    own.set(EntryField::Description, name);
    Ok(own)
}

#[test]
fn test_entry_list_lets_a_condition_keep_a_number() -> Result<()> {
    let mut store = Store::in_memory()?;
    store.save_sap(&postings()?)?;
    let mut list = EntryList::open(book("entry-list-keep", &ROWS)?, &mut store)?;
    assert_eq!(list.was_invoiced("WKZ-9001"), Some(true));
    assert_eq!(list.was_invoiced("WKZ-9002"), Some(false));
    let mut own = over(&list, "WKZ-9002", "Shelf")?;
    own.set(EntryField::Replaces, "WKZ-9002");
    let id = store.add_entry(2026, "", &own)?;
    list.set_saved(store.entries(2026)?);
    assert_eq!(list.status(only(&list)?), EntryStatus::Unconfirmed);
    assert!(list.is_taken("WKZ-9002"));

    // A second one cannot have it too.
    let second = store.add_entry(2026, "", &over(&list, "WKZ-9002", "Fair")?)?;
    list.set_saved(store.entries(2026)?);
    let check = list.check(list.entry(second).context("no entry")?);
    assert_eq!(
        check.problems,
        [EntryProblem::Listed("WKZ-9002".to_owned())]
    );
    store.remove_entry(second)?;

    // The workbook has the number all along, but not the terms.
    store.confirm_entry(id)?;
    store.entries_written(&[(id, Vec::new())], "a.xlsx", 20_700)?;
    list.set_saved(store.entries(2026)?);
    assert_eq!(list.status(only(&list)?), EntryStatus::Written);
    Ok(())
}

#[test]
fn test_entry_list_offers_numbers_without_postings_by_name_only() -> Result<()> {
    let mut store = Store::in_memory()?;
    let list = EntryList::open(book("entry-list-offer", &ROWS)?, &mut store)?;
    assert_eq!(list.was_invoiced("WKZ-9001"), None);
    let id = store.add_entry(2026, "", &over(&list, "", ROWS[1][1])?)?;
    let offered = |store: &mut Store| -> Result<Vec<String>> {
        let list = EntryList::open(book("entry-list-offer-2", &ROWS)?, store)?;
        let entry = list.entry(id).context("no entry")?;
        let rows = list.reusable(entry).into_iter();
        Ok(rows.map(|row| row.id().to_owned()).collect())
    };
    assert_eq!(offered(&mut store)?, ["WKZ-9002"]);
    store.save_entry_fields(id, &[(EntryField::Description, Some("Shelf"))])?;
    assert_eq!(offered(&mut store)?, [""; 0]);
    store.save_sap(&postings()?)?;
    assert_eq!(offered(&mut store)?, ["WKZ-9002"], "9001 is invoiced");
    Ok(())
}

#[test]
fn test_entry_list_warns_about_invoiced_rows() -> Result<()> {
    let mut store = Store::in_memory()?;
    store.save_sap(&postings()?)?;
    let mut list = EntryList::open(book("entry-list-invoiced", &ROWS)?, &mut store)?;
    let mut drafts = [draft(&list)?];
    list.fill_numbers(&mut drafts, None);
    drafts[0].set(EntryField::Replaces, "WKZ-9001");
    let id = store.add_entry(2026, "acme|shelf", &drafts[0])?;
    list.set_saved(store.entries(2026)?);
    assert_eq!(list.check(only(&list)?).hints.len(), 1);
    assert_eq!(list.replacing("WKZ-9001"), Some(id));
    assert_eq!(list.replacing("WKZ-9002"), None);
    assert_eq!(list.of_origin("acme|shelf"), Some(id));
    assert_eq!(list.of_origin("acme|data"), None);
    Ok(())
}

#[test]
fn test_entry_list_forgets_changes_that_are_done() -> Result<()> {
    let mut store = Store::in_memory()?;
    let change = |header: &str, new: EntryCell| PlannedChange {
        id: "WKZ-9002".to_owned(),
        header: header.to_owned(),
        new,
    };
    let open = change("Discount level 1", EntryCell::Share(Decimal::new(1, 2)));
    let done = change("Invoicing", EntryCell::Text("quarterly".to_owned()));
    store.save_entry_changes(2026, &[open.clone(), done])?;
    let list = EntryList::open(book("entry-list-changes", &ROWS)?, &mut store)?;
    assert_eq!(store.entries(2026)?.changes, [open]);
    let changes = list.changes();
    assert!(list.has_changes(&changes));
    let change = changes.first().context("no change")?;
    assert_eq!((change.row, change.old.to_string()), (5, "3%".to_owned()));
    Ok(())
}

/// Signs a draft as the page does.
fn sign(list: &mut EntryList, store: &mut Store, draft: &str, signing: Signing) -> Result<()> {
    let signed = SignedDraft {
        draft: draft.to_owned(),
        signing,
    };
    let book = list.book().map_err(|error| anyhow::anyhow!("{error}"))?;
    let changes = book.sign(&signed, None, 20_700, list.invoiced());
    let changes: Vec<PlannedChange> = changes.iter().map(PlannedChange::from).collect();
    store.save_signed_draft(2026, &signed, &changes)?;
    list.set_saved(store.entries(2026)?);
    Ok(())
}

#[test]
fn test_entry_list_follows_signed_drafts_into_the_workbook() -> Result<()> {
    let drafts = [
        ["Temp-0001", "Data", "0.04"],
        ["Temp-0002", "Shelf", "0.02"],
    ];
    let mut store = Store::in_memory()?;
    store.save_sap(&postings()?)?;
    let mut list = EntryList::open(drafts_book("signed", &ROWS, &drafts)?, &mut store)?;
    assert_eq!(list.items(), [], "the drafts are only offered");
    assert_eq!(list.drafts().len(), 2);
    assert_eq!(list.draft_with("Temp-0002"), Some(1));
    let number = list.signed_number("Temp-0002").context("no number")?;
    assert_eq!(number, "WKZ-9004");
    assert!(!list.is_taken("WKZ-9002"));
    sign(
        &mut list,
        &mut store,
        "Temp-0001",
        Signing::Keeps("WKZ-9002".to_owned()),
    )?;
    let new = Signing::Becomes {
        number: number.clone(),
        replaces: None,
    };
    sign(&mut list, &mut store, "Temp-0002", new)?;
    assert!(list.is_taken("WKZ-9002") && !list.is_taken("WKZ-9001"));
    assert_eq!(
        list.number_problem("Temp-0002", &number),
        Some(EntryProblem::Used(number.clone()))
    );
    assert_eq!(list.number_problem("Temp-0002", "Temp-0002"), None);
    assert_eq!(list.signed().len(), 2);
    // Opening the same workbook again changes nothing.
    let before = list.items().len();
    let list = EntryList::open(drafts_book("signed-same", &ROWS, &drafts)?, &mut store)?;
    assert_eq!(list.items().len(), before);
    // The user has only done the numbers, and the deletion.
    let drafts = [["WKZ-9002", "Data", "0.04"], ["WKZ-9004", "Shelf", "0.02"]];
    let twice = drafts_book("signed-twice", &ROWS, &drafts)?;
    let list = EntryList::open(twice, &mut store)?;
    let waiting: Vec<&str> = list.signed().iter().map(|one| one.draft.as_str()).collect();
    assert_eq!(waiting, ["Temp-0001"], "its old row is still there");
    let after = [ROWS[0]];
    let list = EntryList::open(drafts_book("signed-after", &after, &drafts)?, &mut store)?;
    assert_eq!(list.signed(), []);
    let changes = list.changes();
    let open = |id: &str| changes.iter().filter(|change| change.id == id).count();
    assert_eq!(open("WKZ-9002"), 5, "what makes it count");
    assert_eq!(open("WKZ-9004"), 5, "what makes it count");
    assert_eq!(open("Temp-0001") + open("Temp-0002"), 0);
    Ok(())
}

#[test]
fn test_entry_list_knows_cancelled_rows() -> Result<()> {
    let mut store = Store::in_memory()?;
    let mut list = EntryList::open(book("cancelled", &ROWS)?, &mut store)?;
    let cancel = list
        .book()
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .cancel("WKZ-9001", 20_700);
    let cancel: Vec<PlannedChange> = cancel.iter().map(PlannedChange::from).collect();
    store.save_entry_changes(2026, &cancel)?;
    list.set_saved(store.entries(2026)?);
    assert!(list.is_taken("WKZ-9001") && !list.is_taken("WKZ-9002"));
    Ok(())
}

#[test]
fn test_write_entries_keeps_earlier_files() -> Result<()> {
    let mut store = Store::in_memory()?;
    let list = EntryList::open(book("entry-list-write", &ROWS)?, &mut store)?;
    let mut draft = draft(&list)?;
    draft.set(EntryField::Number, "WKZ-9004");
    let mut order = EntryOrder {
        book: list
            .book()
            .map_err(|error| anyhow::anyhow!("{error}"))?
            .clone(),
        entries: vec![(1, draft)],
        changes: Vec::new(),
        signed: Vec::new(),
        dropped: std::collections::BTreeSet::new(),
        day: 20_700,
        invoiced: None,
    };
    let bytes = entry_bytes(&order)?;
    let dir = TempDir::new("write-entries")?;
    let folder = dir.file("x", b"")?;
    let folder = folder.parent().context("no folder")?;
    let first = write_entries(2026, order.day, &bytes, folder)?;
    let second = write_entries(2026, order.day, &bytes, folder)?;
    assert!(
        first.ends_with("New_conditions_2026_2026-09-04.xlsx"),
        "{first:?}"
    );
    assert_ne!(first, second);
    if let Some((_, draft)) = order.entries.first_mut() {
        draft.clear(EntryField::Kind);
    }
    let error = entry_bytes(&order).err().context("it was written")?;
    assert_eq!(error.to_string(), "new row 1: Kind is missing.");
    Ok(())
}
