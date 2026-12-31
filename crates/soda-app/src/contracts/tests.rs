use anyhow::{Context, Result};

use super::{
    files::{
        open_contracts,
        test_support::{CONTRACT, contract_book, pages, pdf},
    },
    *,
};
use crate::book::test_support::TempDir;

/// The list for the test contract and a file that cannot be read.
fn list(rows: &[[&str; 3]], decisions: ContractDecisions) -> Result<ContractList> {
    // Tests run at the same time.
    let count = rows.len();
    let dir = TempDir::new(&format!("contract-list-{count}-{}", decisions.notes.len()))?;
    let book = dir.file("book.xlsx", &contract_book(rows)?)?;
    let contract = dir.file("acme.pdf", &pdf(CONTRACT)?)?;
    let broken = dir.file("broken.pdf", b"no PDF")?;
    let opened = open_contracts(std::slice::from_ref(&book), &[contract, broken], pages)?;
    Ok(ContractList::new(opened, decisions))
}

/// How many items each list has.
fn counts(list: &ContractList) -> [usize; 5] {
    ContractTab::ALL.map(|tab| list.items(tab).len())
}

#[test]
fn test_contract_list_sorts_conditions_into_lists() -> Result<()> {
    let rows = [
        ["W-1", "Marketing", "0.09"],
        ["W-2", "Promotion", "0.02"],
        ["W-3", "Shelf", "0.3"],
    ];
    let mut list = list(&rows, ContractDecisions::default())?;
    assert_eq!(list.supplier(), &Supplier::Suggested("Acme".to_owned()));
    // The promotion is a service in the workbook, and the data has no row.
    assert_eq!(counts(&list), [2, 0, 1, 1, 1]);
    let missing = list.condition(2).context("no third condition")?;
    let key = missing.missing_key();
    let different = list.condition(1).context("no second condition")?;
    let mut keys = list.findings(different).context("it has to be chosen")?;
    assert_eq!(keys.len(), 1);
    keys.push(key);
    let note = ContractNote {
        note: "agreed".to_owned(),
        day: 1,
    };
    let mut decisions = ContractDecisions::default();
    decisions
        .suppliers
        .insert("Acme Ltd.".to_owned(), "Acme".to_owned());
    decisions.notes = keys.into_iter().map(|key| (key, note.clone())).collect();
    list.set_decisions(decisions);
    assert_eq!(list.supplier(), &Supplier::Chosen("Acme".to_owned()));
    assert_eq!(counts(&list), [0, 2, 1, 1, 1]);
    let accepted = list.condition(1).and_then(|condition| list.note(condition));
    assert_eq!(accepted, Some(&note));
    list.show(1);
    assert!(list.problem().is_some() && list.contract().is_none());
    assert_eq!(counts(&list), [0; 5], "nothing is said to be the same");
    Ok(())
}

#[test]
fn test_contract_list_follows_chosen_rows() -> Result<()> {
    let rows = [
        ["W-1", "Marketing", "0.09"],
        ["W-2", "Marketing", "0.09"],
        ["W-3", "Promotion", "0.02"],
        ["W-4", "Data", "0.01"],
    ];
    let mut list = list(&rows, ContractDecisions::default())?;
    let condition = list.condition(0).context("no condition")?;
    assert_eq!(list.findings(condition), None, "two rows fit");
    assert_eq!(list.tab_of(condition), ContractTab::Open);
    assert_eq!(list.supplier_rows().len(), 4);
    let key = condition.key.clone();
    let first = list.members_with(0, "W-1", true);
    let mut decisions = ContractDecisions::default();
    decisions.choices.insert(key, first);
    list.set_decisions(decisions);
    let condition = list.condition(0).context("no condition")?;
    assert_eq!(ContractList::rows_of(condition), [0]);
    let ids = |members: BTreeSet<String>| members.into_iter().collect::<Vec<_>>();
    assert_eq!(ids(list.members_with(0, "W-2", true)), ["W-1", "W-2"]);
    assert!(list.members_with(0, "W-1", false).is_empty());
    assert_eq!(list.items(ContractTab::Unmentioned), [ContractItem::Row(1)]);
    Ok(())
}
