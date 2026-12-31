use super::*;
use crate::entries::files::test_support::of_last_year;

type Rows<'a> = &'a [[&'a str; 3]];

fn last_book(name: &str, rows: Rows<'_>, drafts: Rows<'_>) -> Result<Result<EntryBook, String>> {
    let dir = TempDir::new(name)?;
    let bytes = of_last_year(&draft_workbook(rows, drafts)?)?;
    let path = dir.file("book.xlsx", &bytes)?;
    Ok(open_contracts(std::slice::from_ref(&path), &[], pages)?.entries)
}

/// The lists of 2025 and 2026.
fn both(name: &str, last: Rows<'_>, this: Rows<'_>, store: &mut Store) -> Result<[EntryList; 2]> {
    let books = vec![
        last_book(&format!("{name}-25"), last, &[])?,
        book(&format!("{name}-26"), this)?,
    ];
    let lists = EntryList::open_all(books, store)?;
    lists.try_into().ok().context("two lists")
}

fn named(list: &EntryList, name: &str) -> Result<EntryDraft> {
    let mut own = draft(list)?;
    own.set(EntryField::Description, name);
    own.clear(EntryField::Number);
    Ok(own)
}

fn number(list: &EntryList, name: &str) -> Result<Option<String>> {
    let mut own = [named(list, name)?];
    list.share_numbers(&mut own);
    list.fill_numbers(&mut own, None);
    let [own] = own;
    Ok(own.get(EntryField::Number).map(str::to_owned))
}

#[test]
fn test_a_new_number_is_free_in_both_workbooks() -> Result<()> {
    let mut store = Store::in_memory()?;
    store.save_sap(&postings()?)?;
    let last = [ROWS[0], ["WKZ-9004", "Shelf", "0.01"]];
    let [last, this] = both("both-free", &last, &ROWS, &mut store)?;
    assert_eq!((last.year(), this.year()), (2025, 2026));
    assert_eq!(number(&this, "Newsletter")?.as_deref(), Some("WKZ-9005"));
    assert_eq!(number(&last, "Newsletter")?.as_deref(), Some("WKZ-9005"));
    // The same condition has one already.
    assert_eq!(number(&this, "Shelf")?.as_deref(), Some("WKZ-9004"));
    assert_eq!(number(&last, "Data")?.as_deref(), Some("WKZ-9002"));
    Ok(())
}

#[test]
fn test_a_number_is_only_shared_by_the_same_supplier() -> Result<()> {
    let mut store = Store::in_memory()?;
    store.save_sap(&postings()?)?;
    let before = [["WKZ-9004", "Shelf", "0.01"]];
    let [_, this] = both("both-shared", &before, &ROWS, &mut store)?;
    let mut own = named(&this, "Shelf")?;
    own.set(EntryField::Number, "WKZ-9004");
    let problems = |store: &mut Store, own: &EntryDraft| -> Result<bool> {
        let id = store.add_entry(2026, "", own)?;
        let [_, list] = both("both-shared", &before, &ROWS, store)?;
        let entry = list.entry(id).context("no entry")?;
        let used = EntryProblem::Used("WKZ-9004".to_owned());
        let is_used = list.check(entry).problems.contains(&used);
        store.remove_entry(id)?;
        Ok(is_used)
    };
    assert!(!problems(&mut store, &own)?);
    own.set(EntryField::Supplier, "Bolt");
    assert!(problems(&mut store, &own)?, "it is Acme's in 2025");
    Ok(())
}

#[test]
fn test_a_condition_for_both_years_is_listed_twice() -> Result<()> {
    let mut store = Store::in_memory()?;
    store.save_sap(&postings()?)?;
    let last = [["WKZ-9001", "Marketing", "0.09"]];
    let [last, this] = both("both-twice", &last, &ROWS, &mut store)?;
    let mut own = named(&last, "Newsletter")?;
    own.set(EntryField::Number, "WKZ-9005");
    own.set(EntryField::From, "01.01.2025");
    own.set(EntryField::Until, "31.12.2025");
    let new = last.drafts_for(&this, &[own.clone()], None);
    let [new] = new.as_slice() else {
        anyhow::bail!("{new:?}");
    };
    let get = |field| new.get(field).unwrap_or_default().to_owned();
    assert_eq!(get(EntryField::Number), "WKZ-9005");
    assert_eq!(
        get(EntryField::From),
        get(EntryField::From).replace("2025", "2026")
    );
    store.add_entry(2025, "a", &own)?;
    store.add_entry(2026, "a", new)?;
    let [last, this] = both("both-twice-2", &ROWS[..1], &ROWS, &mut store)?;
    for list in [&last, &this] {
        let items = list.items();
        let [EntryItem::Entry(id)] = items.as_slice() else {
            anyhow::bail!("{items:?}");
        };
        let entry = list.entry(*id).context("no entry")?;
        assert_eq!(list.check(entry).problems, [], "{}", list.year());
        assert!(list.has_entry("a", None));
        assert!(list.has_entry("", Some("WKZ-9005")));
        assert!(!list.has_entry("", None));
    }
    // A new number is none of them.
    assert_eq!(number(&this, "Leaflet")?.as_deref(), Some("WKZ-9006"));
    // What belongs to another supplier in the other year is replaced.
    own.set(EntryField::Supplier, "Bolt");
    own.set(EntryField::Number, "WKZ-9002");
    let new = last.drafts_for(&this, &[own], None);
    let new = new.first().and_then(|own| own.get(EntryField::Number));
    assert!(new.is_some_and(|own| own != "WKZ-9002"), "{new:?}");
    Ok(())
}

#[test]
fn test_opening_a_workbook_only_finishes_its_own_year() -> Result<()> {
    let mut store = Store::in_memory()?;
    let change = |list: &EntryList| -> Result<PlannedChange> {
        let book = list.book().map_err(|error| anyhow::anyhow!("{error}"))?;
        let changes = book.make_improbable("WKZ-9001");
        changes
            .first()
            .map(PlannedChange::from)
            .context("no change")
    };
    let [last, _] = both("both-own", &ROWS, &ROWS, &mut store)?;
    let own = change(&last)?;
    store.save_entry_changes(2025, std::slice::from_ref(&own))?;
    store.save_entry_changes(2026, std::slice::from_ref(&own))?;
    let done = [["WKZ-9001", "Marketing", "0.09", "improbable"]];
    EntryList::open(status_book("both-own-3", &done, &[])?, &mut store)?;
    assert_eq!(store.entries(2025)?.changes.len(), 1);
    assert_eq!(store.entries(2026)?.changes.len(), 0);
    Ok(())
}

#[test]
fn test_a_draft_signed_in_both_years_gets_one_number() -> Result<()> {
    let mut store = Store::in_memory()?;
    store.save_sap(&postings()?)?;
    let drafts = [["Temp-0001", "Newsletter", "0.04"]];
    let books = vec![
        last_book("both-sign-25", &ROWS, &drafts)?,
        drafts_book("both-sign-26", &ROWS, &drafts)?,
    ];
    let signed = SignedDraft {
        draft: "Temp-0001".to_owned(),
        signing: Signing::Becomes {
            number: "WKZ-9005".to_owned(),
            replaces: None,
        },
    };
    store.save_signed_draft(2025, &signed, &[])?;
    let lists = EntryList::open_all(books, &mut store)?;
    let this = lists.last().context("no list")?;
    assert_eq!(this.signed_number("Temp-0001").as_deref(), Some("WKZ-9005"));
    assert_eq!(this.number_problem("Temp-0001", "WKZ-9005"), None);
    let used = Some(EntryProblem::Used("WKZ-9005".to_owned()));
    assert_eq!(this.number_problem("Temp-0002", "WKZ-9005"), used);
    Ok(())
}
