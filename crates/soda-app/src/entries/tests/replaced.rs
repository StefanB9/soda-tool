use super::*;
use crate::entries::files::test_support::ticket_workbook;

fn names(rows: &[(&EntryRow, bool)]) -> Vec<(String, bool)> {
    let rows = rows.iter();
    rows.map(|(row, ticked)| (row.id().to_owned(), *ticked))
        .collect()
}

const DRAFTS: [[&str; 3]; 2] = [
    ["Temp-0001", "Data", "0.04"],
    ["Temp-0002", "Shelf", "0.02"],
];

#[test]
fn test_replaceable_rows_wait_for_the_drafts() -> Result<()> {
    let mut store = Store::in_memory()?;
    let list = EntryList::open(book("replace-none", &ROWS)?, &mut store)?;
    let own = [("WKZ-9001", false), ("WKZ-9002", false)];
    let own = own.map(|(id, ticked)| (id.to_owned(), ticked));
    assert_eq!(names(&list.replaceable("Acme"))[..2], own, "no draft");
    // A new one on the list is enough.
    let mut new = draft(&list)?;
    new.set(EntryField::Signed, "no");
    new.set(EntryField::Validity, "only 2026");
    let id = store.add_entry(2026, "", &new)?;
    let list = EntryList::open(book("replace-only", &ROWS)?, &mut store)?;
    assert_eq!(names(&list.replaceable("Acme"))[..2], own, "one year");
    store.save_entry_fields(id, &[(EntryField::Validity, Some("permanent"))])?;
    let list = EntryList::open(book("replace-all", &ROWS)?, &mut store)?;
    let rows = list.replaceable("Acme");
    assert!(rows.iter().all(|(_, ticked)| *ticked));
    list.save_replaced(&["WKZ-9001".to_owned()], "ABC-1", &mut store)?;
    let list = EntryList::open(book("replace-one", &ROWS)?, &mut store)?;
    let rows = names(&list.replaceable("Acme"));
    assert!(rows.iter().all(|(id, _)| id != "WKZ-9001"));
    assert_eq!(store.entries(2026)?.replaced.len(), 1, "until it is done");
    Ok(())
}

#[test]
fn test_replaced_rows_count_again_after_the_last_draft() -> Result<()> {
    let mut store = Store::in_memory()?;
    let list = EntryList::open(drafts_book("again", &ROWS, &DRAFTS)?, &mut store)?;
    list.save_replaced(&["WKZ-9001".to_owned()], "", &mut store)?;
    let mut list = EntryList::open(drafts_book("again-2", &ROWS, &DRAFTS)?, &mut store)?;
    assert_eq!(list.open_siblings("Temp-0001"), 1);
    list.cancel_draft("Temp-0001", &mut store)?;
    assert_eq!(list.changes().len(), 1, "another draft is open");
    list.cancel_draft("Temp-0002", &mut store)?;
    assert_eq!(list.changes(), [], "it was never improbable");
    // The same once the workbook has it.
    let mut rows = ROWS.map(|row| [row[0], row[1], row[2], "certain"]);
    rows[0][3] = "improbable";
    let list = EntryList::open(status_book("again-3", &rows, &DRAFTS)?, &mut store)?;
    let status = |list: &EntryList| -> Vec<String> {
        let changes = list.changes().into_iter();
        changes
            .map(|change| format!("{} {}", change.id, change.new))
            .collect()
    };
    let signed = list.signed().to_vec();
    for one in &signed {
        list.take_back(one, &mut store)?;
    }
    list.save_replaced(&["WKZ-9001".to_owned()], "", &mut store)?;
    let mut list = EntryList::open(status_book("again-4", &rows, &DRAFTS)?, &mut store)?;
    for id in ["Temp-0001", "Temp-0002"] {
        list.cancel_draft(id, &mut store)?;
    }
    assert_eq!(status(&list), ["WKZ-9001 certain"]);
    assert_eq!(list.left_improbable("Acme").len(), 0);
    let decided = list.signed().last().context("nothing")?.clone();
    list.take_back(&decided, &mut store)?;
    list.set_saved(store.entries(2026)?);
    assert_eq!(status(&list), [""; 0]);
    assert_eq!(list.left_improbable("Acme").len(), 1);
    let done = EntryList::open(book("again-5", &ROWS)?, &mut store)?;
    assert_eq!(done.saved.replaced.len(), 0, "it counts again");
    Ok(())
}

#[test]
fn test_dropped_rows_are_cancelled_or_deleted_by_invoices() -> Result<()> {
    let mut store = Store::in_memory()?;
    let ends = |list: &EntryList, ids: Option<&BTreeSet<String>>| -> Vec<(String, RowEnd)> {
        let rows = list.dropped("Acme", ids).into_iter();
        rows.map(|(row, end)| (row.id().to_owned(), end)).collect()
    };
    let drafts = [DRAFTS[1]];
    let two = [ROWS[0], ROWS[1]];
    let list = EntryList::open(drafts_book("dropped", &two, &drafts)?, &mut store)?;
    let all = ends(&list, None);
    assert!(all.iter().all(|(_, end)| *end == RowEnd::Stays), "no SAP");
    store.save_sap(&postings()?)?;
    let list = EntryList::open(drafts_book("dropped-2", &two, &drafts)?, &mut store)?;
    let all = ends(&list, None);
    assert!(
        all.iter().all(|(_, end)| *end == RowEnd::Stays),
        "they count, so they can belong to another contract"
    );
    let replaced = two.map(|[id, name, share]| [id, name, share, "improbable"]);
    let list = EntryList::open(status_book("dropped-5", &replaced, &drafts)?, &mut store)?;
    let all = ends(&list, None);
    let expected = [
        ("WKZ-9001".to_owned(), RowEnd::Cancelled),
        ("WKZ-9002".to_owned(), RowEnd::Deleted),
    ];
    assert_eq!(all, expected);
    let list = EntryList::open(drafts_book("dropped-6", &two, &drafts)?, &mut store)?;
    let mentioned = ends(&list, Some(&BTreeSet::from(["WKZ-9001".to_owned()])));
    assert_eq!(mentioned, expected[1..]);
    list.save_ends(&all, 20_700, &mut store)?;
    let list = EntryList::open(drafts_book("dropped-3", &two, &drafts)?, &mut store)?;
    assert_eq!(ends(&list, None), []);
    assert_eq!(list.dropped_ids().collect::<Vec<_>>(), ["WKZ-9002"]);
    assert_eq!(list.changes().len(), 3);
    assert!(list.items().contains(&EntryItem::Dropped(0)));
    let after = EntryList::open(drafts_book("dropped-4", &two[..1], &drafts)?, &mut store)?;
    assert_eq!(after.dropped_ids().count(), 0);
    Ok(())
}

#[test]
fn test_rows_of_other_contracts_are_not_suggested() -> Result<()> {
    let mut store = Store::in_memory()?;
    store.save_sap(&postings()?)?;
    for (ticket, end) in [("ABC-1", RowEnd::Deleted), ("ABC-2", RowEnd::Stays)] {
        let rows = [
            ["ABC-1", "WKZ-9002", "Data", "yes"],
            [ticket, "WKZ-9004", "Fair", "yes"],
        ];
        let dir = TempDir::new(ticket)?;
        let path = dir.file("book.xlsx", &ticket_workbook(&rows)?)?;
        let book = open_contracts(std::slice::from_ref(&path), &[], pages)?.entries;
        let list = EntryList::open(book, &mut store)?;
        let ids = BTreeSet::from(["WKZ-9002".to_owned()]);
        let dropped = list.dropped("Acme", Some(&ids));
        let ends: Vec<RowEnd> = dropped.iter().map(|(_, end)| *end).collect();
        assert_eq!(ends, [end], "{ticket}");
    }
    Ok(())
}
