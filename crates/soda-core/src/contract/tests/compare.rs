use std::collections::BTreeSet;

use anyhow::{Context, Result};
use proptest::prelude::*;
use rust_decimal::Decimal;

use super::{ENGLISH, GERMAN, pages, read_contract};
use crate::{
    contract::{
        Aspect, Contract, ContractBook, ContractCheck, ContractChoices, ContractCondition,
        Matching, compare_contract, read_contract_book, suggest_contract_supplier,
    },
    known::KnownSuppliers,
    layout::test_support::Cells,
};

const HEAD: [&str; 22] = [
    "Condition ID",
    "Supplier (manual)",
    "Description (on JV)",
    "Identifier (for match only)",
    "Currency (manual)",
    "Invoicing",
    "Considered as…",
    "Validity",
    "status of agreement (categorisation)",
    "Condition to be not considered",
    "Levels in € / %",
    "Interpolation",
    "Discount in € / %",
    "Base 2026",
    "Growth level 1",
    "Growth level 2",
    "Growth level 3",
    "Growth level 4",
    "Discount level 1",
    "Discount level 2",
    "Discount level 3",
    "Discount level 4",
];
const REDUCTION: &str = "Purchase Price Reduction";

/// Rows that say the same as the English contract.
const AGREED: [[&str; 22]; 7] = [
    [
        "B-1",
        "Acme",
        "Bonus Dry 30L",
        "D30",
        "EUR",
        "annually",
        REDUCTION,
        "permanent",
        "certain",
        "",
        "in %",
        "yes",
        "in %",
        "",
        "0.1",
        "",
        "",
        "",
        "0.034",
        "",
        "",
        "",
    ],
    [
        "B-2",
        "Acme",
        "Bonus - Vereinbarung",
        "Wet small",
        "EUR",
        "annually",
        REDUCTION,
        "permanent",
        "certain",
        "",
        "in %",
        "yes",
        "in %",
        "",
        "0.1",
        "0.2",
        "0.3",
        "",
        "0.003",
        "0.006",
        "0.027",
        "",
    ],
    [
        "W-1",
        "Acme",
        "Promotion Discount",
        "Total",
        "EUR",
        "bi-annually",
        REDUCTION,
        "permanent",
        "certain",
        "",
        "in €",
        "no",
        "in %",
        "",
        "0",
        "",
        "",
        "",
        "0.030999999999999999",
        "",
        "",
        "",
    ],
    [
        "W-2",
        "Acme",
        "Marketing Rabatt",
        "Total",
        "EUR",
        "quarterly",
        "Service",
        "permanent",
        "certain",
        "",
        "in €",
        "no",
        "in %",
        "",
        "0",
        "",
        "",
        "",
        "0.09",
        "",
        "",
        "",
    ],
    [
        "W-3",
        "Acme",
        "Marketing Rabatt",
        "Wet small",
        "EUR",
        "quarterly",
        "Service",
        "permanent",
        "certain",
        "",
        "in €",
        "no",
        "in %",
        "",
        "0",
        "",
        "",
        "",
        "0.08",
        "",
        "",
        "",
    ],
    [
        "W-4",
        "Acme",
        "Autoship Discount",
        "Autoship",
        "EUR",
        "quarterly",
        REDUCTION,
        "permanent",
        "certain",
        "",
        "in €",
        "no",
        "in %",
        "",
        "0",
        "",
        "",
        "",
        "0.04",
        "",
        "",
        "",
    ],
    [
        "W-5",
        "Acme",
        "Shop Consultant",
        "Total",
        "EUR",
        "quarterly",
        "Service",
        "only 2025",
        "certain",
        "",
        "in €",
        "no",
        "in €",
        "",
        "0",
        "",
        "",
        "",
        "80000",
        "",
        "",
        "",
    ],
];

fn book(rows: &[[&str; 22]]) -> Result<ContractBook> {
    let mut lines: Vec<&[&str]> = vec![&HEAD];
    lines.extend(rows.iter().map(<[_; 22]>::as_slice));
    Ok(read_contract_book(&Cells::new(1, &lines))?)
}

/// The agreed rows with another text in one column of one row.
fn changed(row: usize, column: &str, text: &'static str) -> Result<ContractBook> {
    let mut rows = AGREED;
    let column = HEAD.iter().position(|head| *head == column);
    let cell = rows
        .get_mut(row)
        .zip(column)
        .and_then(|(row, column)| row.get_mut(column));
    *cell.context("no such cell")? = text;
    book(&rows)
}

fn english() -> Result<Contract> {
    Ok(read_contract(&pages(ENGLISH)?)?)
}

fn compare(book: &ContractBook) -> Result<ContractCheck> {
    Ok(compare_contract(
        &english()?,
        "Acme",
        book,
        &ContractChoices::new(),
    ))
}

/// The numbers of the rows that belong to each condition.
fn matched<'a>(check: &ContractCheck, book: &'a ContractBook) -> Vec<Vec<&'a str>> {
    let ids = |rows: &[usize]| -> Vec<&'a str> {
        let rows = rows.iter().filter_map(|row| book.rows.get(*row));
        rows.map(|row| row.id.as_str()).collect()
    };
    check
        .conditions
        .iter()
        .map(|condition| match &condition.matching {
            Matching::Rows(rows) => ids(&rows.iter().map(|row| row.row).collect::<Vec<_>>()),
            Matching::Choose(rows) => {
                let mut rows = ids(rows);
                rows.push("?");
                rows
            }
            Matching::None => Vec::new(),
        })
        .collect()
}

/// Every difference as its aspect, the contract's and the workbook's value.
fn differences(check: &ContractCheck) -> Vec<(Aspect, &str, &str)> {
    check
        .conditions
        .iter()
        .filter_map(|condition| match &condition.matching {
            Matching::Rows(rows) => Some(rows),
            _ => None,
        })
        .flatten()
        .flat_map(|row| &row.differences)
        .map(|found| {
            (
                found.aspect,
                found.contract.as_str(),
                found.workbook.as_str(),
            )
        })
        .collect()
}

#[test]
fn test_compare_finds_no_difference_in_the_agreed_rows() -> Result<()> {
    let book = book(&AGREED)?;
    let check = compare(&book)?;
    let ids = [
        ["B-1"],
        ["B-2"],
        ["W-1"],
        ["W-2"],
        ["W-3"],
        ["W-4"],
        ["W-5"],
    ];
    assert_eq!(matched(&check, &book), ids);
    // The consultant has a period of its own, so its year is no difference.
    assert_eq!(differences(&check), []);
    assert_eq!(check.unmentioned, [0; 0]);
    Ok(())
}

#[test]
fn test_compare_shows_each_kind_of_difference() -> Result<()> {
    let cases = [
        (
            2,
            "Discount level 1",
            "0.03",
            Aspect::Discount,
            "3.1%",
            "3%",
        ),
        (
            6,
            "Discount level 1",
            "90000",
            Aspect::Discount,
            "80,000.00",
            "90,000.00",
        ),
        (
            3,
            "Currency (manual)",
            "GBP",
            Aspect::Currency,
            "EUR",
            "GBP",
        ),
        (
            3,
            "Invoicing",
            "annually",
            Aspect::Invoicing,
            "quarterly",
            "annually",
        ),
        (
            2,
            "Considered as…",
            "Service",
            Aspect::Kind,
            "price reduction",
            "service",
        ),
        (1, "Interpolation", "no", Aspect::Interpolation, "yes", "no"),
        (
            3,
            "Validity",
            "only 2026",
            Aspect::Extension,
            "extended every year",
            "only 2026",
        ),
        (
            3,
            "status of agreement (categorisation)",
            "old",
            Aspect::Counts,
            "agreed",
            "does not count",
        ),
        (
            0,
            "Growth level 1",
            "0.05",
            Aspect::Levels,
            "from 10%: 3.4%",
            "from 5%: 3.4%",
        ),
    ];
    for (row, column, text, aspect, contract, workbook) in cases {
        let check = compare(&changed(row, column, text)?)?;
        assert_eq!(
            differences(&check),
            [(aspect, contract, workbook)],
            "{column}"
        );
    }
    Ok(())
}

#[test]
fn test_compare_shows_a_rise_from_zero_only_if_interpolated() -> Result<()> {
    let mut rows = AGREED;
    let [first, ..] = &mut rows;
    let start = HEAD
        .iter()
        .position(|head| *head == "Growth level 1")
        .context("no levels")?;
    let discount = HEAD
        .iter()
        .position(|head| *head == "Discount level 1")
        .context("none")?;
    for (at, text) in [
        (start, "0"),
        (start + 1, "0.1"),
        (discount, "0"),
        (discount + 1, "0.034"),
    ] {
        *first.get_mut(at).context("no cell")? = text;
    }
    let check = compare(&book(&rows)?)?;
    let expected = (
        Aspect::Levels,
        "from 10%: 3.4%",
        "from 0%: 0%, from 10%: 3.4%",
    );
    assert_eq!(differences(&check), [expected]);
    let interpolation = HEAD
        .iter()
        .position(|head| *head == "Interpolation")
        .context("none")?;
    let [first, ..] = &mut rows;
    *first.get_mut(interpolation).context("no cell")? = "no";
    let check = compare(&book(&rows)?)?;
    assert_eq!(differences(&check), [(Aspect::Interpolation, "yes", "no")]);
    Ok(())
}

#[test]
fn test_compare_lets_the_user_choose_between_equal_rows() -> Result<()> {
    let mut rows = AGREED.to_vec();
    let mut twin = AGREED[3];
    twin[0] = "W-9";
    rows.push(twin);
    let book = book(&rows)?;
    let check = compare(&book)?;
    let own = |check: &ContractCheck| matched(check, &book).get(3).cloned();
    assert_eq!(own(&check), Some(vec!["W-2", "W-9", "?"]));
    assert!(check.unmentioned.is_empty(), "both could be meant");
    // One condition can be split over several rows.
    let key = check.conditions.get(3).context("no condition")?.key.clone();
    let both = BTreeSet::from(["W-2".to_owned(), "W-9".to_owned()]);
    let choices = ContractChoices::from([(key.clone(), both)]);
    let check = compare_contract(&english()?, "Acme", &book, &choices);
    assert_eq!(own(&check), Some(vec!["W-2", "W-9"]));
    let choices = ContractChoices::from([(key, BTreeSet::from(["W-9".to_owned()]))]);
    let check = compare_contract(&english()?, "Acme", &book, &choices);
    assert_eq!(own(&check), Some(vec!["W-9"]));
    let unmentioned: Vec<_> = check
        .unmentioned
        .iter()
        .filter_map(|row| book.rows.get(*row))
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(unmentioned, ["W-2"]);
    Ok(())
}

#[test]
fn test_compare_knows_a_row_by_exactly_its_name() -> Result<()> {
    // For its products the terms are new, and the row does not name them.
    let mut rows = AGREED;
    rows[4][3] = "Other";
    rows[4][18] = "0.07";
    let renewed = book(&rows)?;
    let check = compare(&renewed)?;
    assert_eq!(matched(&check, &renewed).get(4), Some(&vec!["W-3"]));
    assert!(differences(&check).contains(&(Aspect::Discount, "8%", "7%")));
    // Words that only mean the same are not enough.
    rows[4][2] = "Marketing Discount";
    let alike = book(&rows)?;
    let check = compare(&alike)?;
    assert_eq!(matched(&check, &alike).get(4), Some(&vec!["W-3", "?"]));
    // With two conditions of that name and one row it could be either.
    let mut one = AGREED.to_vec();
    one.remove(4);
    one[3][18] = "0.07";
    let one = book(&one)?;
    let check = compare(&one)?;
    let found = matched(&check, &one);
    assert_eq!(found.get(3), Some(&vec!["W-2", "?"]));
    assert_eq!(found.get(4), Some(&vec!["W-2", "?"]));
    Ok(())
}

#[test]
fn test_compare_never_guesses_by_value_or_name_alone() -> Result<()> {
    // Another name with the same value may be it.
    let renamed = changed(6, "Description (on JV)", "Shelf Budget")?;
    let own = |book: &ContractBook| -> Result<Option<Vec<String>>> {
        let check = compare(book)?;
        let last = matched(&check, book).last().cloned();
        Ok(last.map(|ids| ids.into_iter().map(str::to_owned).collect()))
    };
    assert_eq!(own(&renamed)?, Some(vec!["W-5".to_owned(), "?".to_owned()]));
    // Without any row the condition is missing.
    let fewer = book(AGREED.get(..6).context("too few")?)?;
    assert_eq!(own(&fewer)?, Some(Vec::new()));
    // Rows of others are not looked at.
    let foreign = changed(6, "Supplier (manual)", "Bolt")?;
    assert_eq!(own(&foreign)?, Some(Vec::new()));
    Ok(())
}

#[test]
fn test_compare_says_what_is_not_stated() -> Result<()> {
    let text = ENGLISH.replace(
        "Marketing Rabatt²⁾ | 215 Quarterly payment",
        "Marketing Rabatt",
    );
    let contract = read_contract(&pages(&text)?)?;
    let check = compare_contract(&contract, "Acme", &book(&AGREED)?, &ContractChoices::new());
    let marketing = check.conditions.get(3).context("no condition")?;
    let Matching::Rows(rows) = &marketing.matching else {
        anyhow::bail!("not matched");
    };
    let unclear: Vec<_> = rows.iter().map(|row| row.unclear.as_slice()).collect();
    assert_eq!(unclear, [[Aspect::Invoicing, Aspect::Kind]]);
    Ok(())
}

#[test]
fn test_compare_notices_a_contract_that_ended() -> Result<()> {
    let text = ENGLISH.replace(
        "it shall automatically be extended for another year.",
        "it ends.",
    );
    let contract = read_contract(&pages(&text)?)?;
    assert!(!contract.extended);
    let choices = ContractChoices::new();
    let check = compare_contract(&contract, "Acme", &book(&AGREED)?, &choices);
    let ended: Vec<_> = differences(&check)
        .into_iter()
        .filter(|found| found.0 == Aspect::Extension)
        .collect();
    assert_eq!(
        ended.first(),
        Some(&(Aspect::Extension, "only 2025", "permanent"))
    );
    assert_eq!(ended.len(), 6, "the seventh has a period of its own");
    Ok(())
}

#[test]
fn test_suggest_contract_supplier_by_name() -> Result<()> {
    let mut rows = AGREED.to_vec();
    let [_, second, third, ..] = rows.as_mut_slice() else {
        anyhow::bail!("too few rows");
    };
    second[1] = "Bolt";
    third[1] = "Bolt G";
    let book = book(&rows)?;
    let german = read_contract(&pages(GERMAN)?)?;
    assert_eq!(suggest_contract_supplier(&english()?, &book), Some("Acme"));
    assert_eq!(
        suggest_contract_supplier(&german, &book),
        None,
        "two are similar"
    );
    let mut nameless = german;
    nameless.supplier = None;
    assert_eq!(suggest_contract_supplier(&nameless, &book), None);
    assert_eq!(book.suppliers(), ["Acme", "Bolt", "Bolt G"]);
    Ok(())
}

#[test]
fn test_suggest_contract_supplier_with_one_letter_apart() -> Result<()> {
    let mut rows = AGREED.to_vec();
    let [first, second, third, ..] = rows.as_mut_slice() else {
        anyhow::bail!("too few rows");
    };
    first[1] = "DUNEFODDER";
    second[1] = "Echo";
    third[1] = "Elm Garden";
    let book = book(&rows)?;
    let suggested = |name: &str| -> Result<Option<&str>> {
        let mut contract = english()?;
        contract.supplier = Some(name.to_owned());
        Ok(suggest_contract_supplier(&contract, &book))
    };
    for name in ["Dunnefodder GMBH", "Dnefodder", "Dumefodder Ltd."] {
        assert_eq!(suggested(name)?, Some("DUNEFODDER"), "{name}");
    }
    assert_eq!(suggested("Dummefodder")?, None, "two letters");
    assert_eq!(suggested("Ecko")?, None, "too short");
    assert_eq!(suggested("Dune")?, Some("DUNEFODDER"), "as before");
    Ok(())
}

#[test]
fn test_difference_keys_change_with_the_values() -> Result<()> {
    let key = |text: &'static str| -> Result<String> {
        let check = compare(&changed(2, "Discount level 1", text)?)?;
        let found = check
            .conditions
            .iter()
            .find_map(|condition| match &condition.matching {
                Matching::Rows(rows) => rows.iter().find_map(|row| row.differences.first()),
                _ => None,
            });
        Ok(found.context("no difference")?.key.clone())
    };
    assert_eq!(key("0.03")?, key("0.030")?);
    assert_ne!(key("0.03")?, key("0.04")?);
    Ok(())
}

#[test]
fn test_read_contract_book_needs_its_columns() {
    let cells = Cells::new(1, &[&["Condition ID", "Supplier (manual)"]]);
    assert!(read_contract_book(&cells).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// Rows are used once, and a value that differs is always shown.
    #[test]
    fn test_compare_uses_each_row_once(
        shares in prop::collection::vec(1_i64..6, 7),
        names in prop::collection::vec(0_usize..4, 7),
    ) {
        let name = |at: usize| ["Marketing", "Promotion", "Data", "Shelf"].get(at).copied().unwrap_or_default();
        let texts: Vec<String> = shares.iter().map(|share| Decimal::new(*share, 2).to_string()).collect();
        let rows: Vec<[&str; 22]> = AGREED.iter().zip(&texts).zip(&names).map(|((row, share), at)| {
            let mut row = *row;
            row[2] = name(*at);
            row[18] = share.as_str();
            row
        }).collect();
        let (Ok(book), Ok(contract)) = (book(&rows), english()) else {
            return Err(TestCaseError::fail("cannot read"));
        };
        let check = compare_contract(&contract, "Acme", &book, &ContractChoices::new());
        let mut used = BTreeSet::new();
        for condition in &check.conditions {
            if let Matching::Rows(rows) = &condition.matching {
                for row in rows {
                    prop_assert!(used.insert(row.row));
                    let own = book.rows.get(row.row).and_then(|row| row.offer.as_ref());
                    let shown = row.differences.iter().any(|found| matches!(found.aspect, Aspect::Discount | Aspect::Levels));
                    prop_assert_eq!(shown, own != Some(&condition.term.offer));
                }
            }
        }
        prop_assert!(check.unmentioned.iter().all(|row| !used.contains(row)));
        prop_assert_eq!(check.conditions.len(), contract.terms.len());
    }
}

/// Suppliers without conditions.
fn others(names: &[&str]) -> Result<KnownSuppliers> {
    let mut lines: Vec<Vec<&str>> = vec![vec!["Supplier (manual)", "Contractor", "Pur. Org."]];
    lines.extend(names.iter().map(|name| vec![*name, "Shop AG", "shop"]));
    let lines: Vec<&[&str]> = lines.iter().map(Vec::as_slice).collect();
    let mut known = KnownSuppliers::default();
    known.add(&Cells::new(1, &lines))?;
    Ok(known)
}

#[test]
fn test_contract_book_has_suppliers_without_conditions() -> Result<()> {
    let book = book(&AGREED)?.with_suppliers(&others(&["Bolt", "ACME", "Cork & Nut"])?);
    assert_eq!(book.suppliers(), ["Acme"], "with conditions");
    assert_eq!(book.others(), ["Bolt", "Cork & Nut"], "not Acme again");
    assert_eq!(book.supplier_spelled("cork&nut"), Some("Cork & Nut"));
    assert_eq!(book.supplier_spelled("acme"), Some("Acme"));
    assert_eq!(book.supplier_spelled("Acme Ltd."), None);
    assert_eq!(book.supplier_spelled(""), None);
    assert_eq!(book.suppliers_like("Acme Ltd."), ["Acme"]);
    assert_eq!(book.suppliers_like("Cork & Nut East"), ["Cork & Nut"]);
    assert_eq!(book.suppliers_like("Dune"), [""; 0]);
    Ok(())
}

#[test]
fn test_suggest_contract_supplier_without_conditions() -> Result<()> {
    let named = |name: &str| -> Result<Contract> {
        let mut contract = english()?;
        contract.supplier = Some(name.to_owned());
        Ok(contract)
    };
    let known = others(&[
        "Bolt", "Boltons", "Acmesia", "Acme E", "Elm East", "Elm West",
    ])?;
    let book = book(&AGREED)?.with_suppliers(&known);
    for (name, supplier) in [
        ("Acme Ltd.", Some("Acme")),
        ("Bolt", Some("Bolt")),
        ("Bolt Ltd.", Some("Bolt")),
        ("Elm West", Some("Elm West")),
        ("Acme East Ltd.", None),
        ("Elm", None),
        ("Dune", None),
    ] {
        let contract = named(name)?;
        assert_eq!(
            suggest_contract_supplier(&contract, &book),
            supplier,
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn test_compare_contract_finds_nothing_for_a_new_supplier() -> Result<()> {
    let contract = english()?;
    let check = compare_contract(
        &contract,
        "Dune",
        &book(&AGREED)?,
        &ContractChoices::default(),
    );
    assert_eq!(check.conditions.len(), contract.terms.len());
    let is_new = |condition: &ContractCondition| matches!(condition.matching, Matching::None);
    assert!(check.conditions.iter().all(is_new));
    assert_eq!(check.unmentioned, [0; 0]);
    Ok(())
}
