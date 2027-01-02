//! Written rows once they are pasted into the workbook.

use super::*;

/// A written condition "Shelf" with 2%.
fn written(store: &mut Store, name: &str, number: &str) -> Result<i64> {
    store.save_sap(&postings()?)?;
    let list = EntryList::open(book(name, &ROWS)?, store)?;
    let mut own = draft(&list)?;
    own.set(EntryField::Number, number);
    let id = store.add_entry(2026, "", &own)?;
    store.confirm_entry(id)?;
    let book = list.book().map_err(|error| anyhow::anyhow!("{error}"))?;
    let cells = book.written_cells(&own, 20_700, list.invoiced());
    store.entries_written(&[(id, cells)], "a.xlsx", 20_700)?;
    Ok(id)
}

/// The list next to a workbook that has the condition with this share.
fn after(store: &mut Store, name: &str, share: &str) -> Result<EntryList> {
    let mut rows = ROWS.to_vec();
    rows.push(["WKZ-9004", "Shelf", share]);
    EntryList::open(book(name, &rows)?, store)
}

fn headers(list: &EntryList) -> Result<Vec<String>> {
    let cells = list.differences(only(list)?);
    Ok(cells.into_iter().map(|cell| cell.header).collect())
}

#[test]
fn test_a_wrong_row_differs_until_it_is_corrected() -> Result<()> {
    let mut store = Store::in_memory()?;
    written(&mut store, "pasted-before", "WKZ-9004")?;
    let list = EntryList::open(book("pasted-not", &ROWS)?, &mut store)?;
    assert_eq!(list.status(only(&list)?), EntryStatus::Written);
    let list = after(&mut store, "pasted-wrong", "0.2")?;
    assert_eq!(list.status(only(&list)?), EntryStatus::Differs);
    assert_eq!(headers(&list)?, ["Discount level 1"]);
    let list = after(&mut store, "pasted-right", "0.02")?;
    assert_eq!(list.status(only(&list)?), EntryStatus::InWorkbook);
    assert_eq!(headers(&list)?, [""; 0]);
    // It was right once; what changes later is not about the paste.
    let list = after(&mut store, "pasted-later", "0.2")?;
    assert_eq!(list.status(only(&list)?), EntryStatus::InWorkbook);
    Ok(())
}

#[test]
fn test_the_user_can_say_that_the_workbook_is_right() -> Result<()> {
    let mut store = Store::in_memory()?;
    let id = written(&mut store, "pasted-accept", "WKZ-9004")?;
    let mut list = after(&mut store, "pasted-accepted", "0.2")?;
    store.finish_entry(id)?;
    list.set_saved(store.entries(2026)?);
    assert_eq!(list.status(only(&list)?), EntryStatus::InWorkbook);
    assert_eq!(headers(&list)?, [""; 0]);
    Ok(())
}

#[test]
fn test_a_number_that_is_used_again_is_not_pasted_yet() -> Result<()> {
    let mut store = Store::in_memory()?;
    written(&mut store, "pasted-again", "WKZ-9002")?;
    let list = EntryList::open(book("pasted-untouched", &ROWS)?, &mut store)?;
    assert_eq!(list.status(only(&list)?), EntryStatus::Written);
    let mut rows = ROWS;
    rows[1] = ["WKZ-9002", "Shelf", "0.03"];
    let list = EntryList::open(book("pasted-half", &rows)?, &mut store)?;
    assert_eq!(list.status(only(&list)?), EntryStatus::Differs);
    assert_eq!(headers(&list)?, ["Discount level 1"]);
    Ok(())
}
