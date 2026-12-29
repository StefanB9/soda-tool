//! Contracts with more than the page with the conditions.

use std::collections::BTreeSet;

use anyhow::{Context, Result};

use super::{ENGLISH, GERMAN, pages, read_contract};
use crate::contract::{
    Contract, ContractBook, ContractChoices, ContractError, compare_contract, read_contracts,
};

/// Says something about everything that the conditions say, too.
const GENERAL: &str = "\
0 | 32 Annual Agreement
10 | 32 1) The parties agree on 5% interest.
20 | 32 Term of the Agreement
30 | 32 Valid from 01.02.2020 until 01.02.2021.
40 | 32 Conditions I (see Annex 1) and
50 | 32 Conditions III are agreed separately.";
const ANNEX: &str = "\
0 | 32 Annex 2 - Logistics
10 | 32 1) Pallets cost 7% more.
20 | 32 Other conditions
30 | 32 Late delivery - 2% per day.";
const PICTURE: &str = "0 | 17 Docusign Envelope ID: 1";

fn read(parts: &[&str]) -> Result<Vec<Result<Contract, ContractError>>> {
    Ok(read_contracts(&pages(&parts.join("\n\n"))?))
}

fn alone(text: &str) -> Result<Contract> {
    Ok(read_contract(&pages(text)?)?)
}

#[test]
fn test_read_contracts_finds_the_conditions_among_other_pages() -> Result<()> {
    let read = read(&[GENERAL, ANNEX, ENGLISH, ANNEX, GENERAL])?;
    assert_eq!(read, [Ok(alone(ENGLISH)?)]);
    Ok(())
}

#[test]
fn test_read_contracts_reads_every_condition_page() -> Result<()> {
    let read = read(&[GENERAL, ENGLISH, ANNEX, GERMAN])?;
    let mut german = alone(GERMAN)?;
    german.part = 2;
    assert_eq!(read, [Ok(alone(ENGLISH)?), Ok(german)]);
    Ok(())
}

#[test]
fn test_read_contracts_reads_two_tables_on_a_page() -> Result<()> {
    let (_, second) = GERMAN
        .split_once("unterzeichnet wurde.\n")
        .context("no title")?;
    let read = read(&[&format!("{GERMAN}\n{second}")])?;
    let mut again = alone(GERMAN)?;
    again.part = 2;
    assert_eq!(read, [Ok(alone(GERMAN)?), Ok(again)]);
    Ok(())
}

#[test]
fn test_read_contracts_says_which_table_is_unread() -> Result<()> {
    // The second table does not start as usual.
    let other = GERMAN.replace("Kondition I (", "Rabatte (");
    let unread = Err(ContractError::OtherLayout("Conditions I"));
    assert_eq!(
        read(&[ENGLISH, &other])?,
        [Ok(alone(ENGLISH)?), unread.clone()]
    );
    assert_eq!(read(&[&other, ENGLISH])?.len(), 2);
    assert!(read(&[&other, ENGLISH])?.contains(&unread));
    let damaged = GERMAN.replace("2,15%", "\u{FFFD}%");
    assert_eq!(
        read(&[ENGLISH, &damaged])?,
        [Ok(alone(ENGLISH)?), Err(ContractError::Letters)]
    );
    Ok(())
}

#[test]
fn test_read_contracts_names_pages_that_are_pictures() -> Result<()> {
    let read = read(&[PICTURE, ENGLISH, PICTURE])?;
    let [Ok(contract)] = read.as_slice() else {
        anyhow::bail!("not one contract: {read:?}");
    };
    let mut expected = alone(ENGLISH)?;
    // The contract has two pages itself.
    for page in [4, 1] {
        let text = format!("Page {page} is empty or only a picture. Check it yourself.");
        expected.to_read.insert(0, text);
    }
    assert_eq!(contract, &expected);
    Ok(())
}

#[test]
fn test_read_contracts_without_conditions() -> Result<()> {
    let only = |error| -> Result<Contract, ContractError> { Err(error) };
    assert_eq!(read(&[PICTURE, PICTURE])?, [only(ContractError::NoText)]);
    assert_eq!(read(&[ANNEX, PICTURE])?, [only(ContractError::Pictures)]);
    let missing = ContractError::OtherLayout("Conditions I");
    assert_eq!(read(&[ANNEX])?, [only(missing)]);
    assert_eq!(read_contracts(&[]), [only(ContractError::NoText)]);
    Ok(())
}

#[test]
fn test_read_contracts_takes_the_supplier_next_to_the_conditions() -> Result<()> {
    let other = "0 | 32 This relates to the NDA signed with Cork Ltd. on 01.01.2019.";
    assert_eq!(read(&[other, ENGLISH])?, [Ok(alone(ENGLISH)?)]);
    // The title can stand on a page of its own.
    let (title, table) = ENGLISH.split_once("76 | 32").context("no title")?;
    let read = read(&[title.trim_end(), &format!("76 | 32{table}")])?;
    assert_eq!(read, [Ok(alone(ENGLISH)?)]);
    Ok(())
}

#[test]
fn test_compare_contract_keeps_the_tables_of_a_file_apart() -> Result<()> {
    let mut contract = alone(GERMAN)?;
    let keys = |contract: &Contract| -> BTreeSet<String> {
        let check = compare_contract(
            contract,
            "Bolt",
            &ContractBook::default(),
            &ContractChoices::default(),
        );
        check.conditions.into_iter().map(|own| own.key).collect()
    };
    let first = keys(&contract);
    assert!(
        first.contains("bolt|werbung|"),
        "as saved before: {first:?}"
    );
    contract.part = 2;
    assert!(first.is_disjoint(&keys(&contract)));
    Ok(())
}
