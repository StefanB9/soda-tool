use std::collections::BTreeSet;

use anyhow::{Context, Result};
use proptest::prelude::*;
use rust_decimal::Decimal;

use super::{ROWS, book, conditions, contract, draft, figures, share, term, value};
use crate::{
    calculate::{Invoicing, Level, Unit},
    contract::Offer,
    entry::{
        EntryDraft, EntryField, EntryHint, EntryProblem, Numbers, read::parse_offer,
        read_entry_book,
    },
    known::KnownSuppliers,
    layout::test_support::Cells,
};

#[test]
fn test_prefill_takes_the_contract_and_the_suppliers_rows() -> Result<()> {
    let draft = book()?.prefill(&contract(), &term("Newsletter", None, share(3)), "Acme");
    let expected = [
        (EntryField::Description, "Newsletter"),
        (EntryField::Grants, "3%"),
        (EntryField::Interpolated, "no"),
        (EntryField::Incremental, "no"),
        (EntryField::Currency, "EUR"),
        (EntryField::Invoicing, "quarterly"),
        (EntryField::Kind, "Service"),
        (EntryField::Validity, "permanent"),
        (EntryField::ContractYear, "2026"),
        (EntryField::Signed, "yes"),
        (EntryField::From, "01.01.2026"),
        (EntryField::Until, "31.12.2026"),
        (EntryField::Supplier, "Acme"),
        (EntryField::Organisation, "shop"),
        (EntryField::Contractor, "Shop AG"),
        (EntryField::SapNumber, "77"),
        (EntryField::Source, "Supplier Report"),
        (EntryField::Identifier, "Total"),
    ];
    for (field, text) in expected {
        assert_eq!(value(&draft, field)?, text, "{field:?}");
    }
    assert_eq!(draft.get(EntryField::Number), None);
    Ok(())
}

#[test]
fn test_prefill_matches_ranges_and_autoshipments_like_their_rows() -> Result<()> {
    let book = book()?;
    let matched = |name: &str, range: Option<&str>| -> (Option<String>, Option<String>) {
        let draft = book.prefill(&contract(), &term(name, range, share(1)), "Acme");
        let own = |field| draft.get(field).map(str::to_owned);
        (own(EntryField::Source), own(EntryField::Identifier))
    };
    let pair = |a: &str, b: &str| (Some(a.to_owned()), Some(b.to_owned()));
    assert_eq!(
        matched("Autoshipment", None),
        pair("SAP", "Autoship - Sales Price")
    );
    assert_eq!(
        matched("Bonus", Some("Dry food 30L")),
        pair("Supplier Report", "Dry 30L")
    );
    // No row has this range, so the user has to say it.
    assert_eq!(matched("Bonus", Some("Wet")), (None, None));
    let draft = book.prefill(&contract(), &term("Data", None, share(1)), "Bolt");
    assert_eq!(
        draft.get(EntryField::Source),
        Some(""),
        "Bolt is not matched"
    );
    let unknown = book.prefill(&contract(), &term("Data", None, share(1)), "Dune");
    assert_eq!(unknown.get(EntryField::Source), None);
    assert_eq!(unknown.get(EntryField::Contractor), None);
    Ok(())
}

#[test]
fn test_prefill_leaves_open_what_the_contract_does_not_say() -> Result<()> {
    let book = book()?;
    let mut contract = contract();
    contract.extended = false;
    let mut own = term("Data", Some("Dry"), share(1));
    own.invoicing = Some(Invoicing::OneOff(None));
    own.kind = None;
    let draft = book.prefill(&contract, &own, "Acme");
    assert_eq!(value(&draft, EntryField::Description)?, "Data - Dry");
    assert_eq!(value(&draft, EntryField::Validity)?, "only 2026");
    for field in [
        EntryField::Kind,
        EntryField::From,
        EntryField::Until,
        EntryField::Due,
    ] {
        assert_eq!(draft.get(field), None, "{field:?}");
    }
    own.own_period = true;
    let draft = book.prefill(&contract, &own, "Acme");
    assert_eq!(draft.get(EntryField::Validity), None);
    Ok(())
}

#[test]
fn test_numbers_stay_close_to_the_suppliers_own() {
    let used = [
        "WKZ-9001", "WKZ-9010", "WKZ-9011", "WKZ-9013", "WKZ-9100", "BON-9002", "Temp-92", "other",
    ];
    let numbers = Numbers::new(used);
    let suggest = |prefix: &str, own: &[&str], count| numbers.suggest(prefix, own, count);
    assert_eq!(
        suggest("WKZ", &["WKZ-9011"], 1).as_deref(),
        Some("WKZ-9012")
    );
    assert_eq!(
        suggest("WKZ", &["WKZ-9011"], 2).as_deref(),
        Some("WKZ-9008")
    );
    assert_eq!(
        suggest("WKZ", &["WKZ-9013"], 5).as_deref(),
        Some("WKZ-9014")
    );
    assert_eq!(
        suggest("BON", &["WKZ-9011"], 1).as_deref(),
        Some("BON-0001"),
        "other letters are not close"
    );
    assert_eq!(
        suggest("Temp", &["Temp-92"], 1).as_deref(),
        Some("Temp-0093")
    );
    assert_eq!(suggest("WKZ", &[], 9_999), None);
    assert!(numbers.has("Temp-0092") && !numbers.has("WKZ-9012"));
    let mut fewer = numbers.clone();
    for id in ["Temp-92", "WKZ-9012", "other"] {
        fewer.remove(id);
    }
    assert!(!fewer.has("Temp-0092") && fewer.has("WKZ-9011"));
}

#[test]
fn test_numbers_without_own_ones_are_the_first_block() {
    let used = (1..=9_000).chain([9_002, 9_005, 9_099]);
    let used: Vec<String> = used.map(|number| format!("WKZ-{number:04}")).collect();
    let numbers = Numbers::new(used.iter().map(String::as_str));
    for (count, first) in [(1, 9_001), (2, 9_003), (3, 9_006), (94, 9_100)] {
        let first = format!("WKZ-{first}");
        assert_eq!(numbers.suggest("WKZ", &[], count), Some(first), "{count}");
    }
    let first = Numbers::default().suggest("BON", &[], 5);
    assert_eq!(first.as_deref(), Some("BON-0001"));
}

#[test]
fn test_fill_numbers_gives_one_block_for_each_kind() -> Result<()> {
    let book = book()?;
    let numbers = Numbers::new(book.numbers());
    let named = |name: &str| book.prefill(&contract(), &term(name, None, share(3)), "Acme");
    let mut unsigned = named("Newsletter");
    unsigned.set(EntryField::Signed, "no");
    let mut kept = named("Shop");
    kept.set(EntryField::Number, "WKZ-9999");
    let mut drafts = [
        named("Newsletter"),
        named("Growth bonus"),
        unsigned,
        kept,
        named("Shop"),
    ];
    book.fill_numbers(&mut drafts, &numbers, &[]);
    let found: Vec<_> = drafts
        .iter()
        .map(|draft| draft.get(EntryField::Number))
        .collect();
    let expected = ["WKZ-9054", "BON-9041", "Temp-0004", "WKZ-9999", "WKZ-9055"];
    assert_eq!(found, expected.map(Some));
    Ok(())
}

/// The problems and hints after one field changed; `None` clears it.
fn changed(field: EntryField, text: Option<&str>) -> Result<(Vec<EntryProblem>, Vec<EntryHint>)> {
    let book = book()?;
    let mut draft = draft()?;
    match text {
        Some(text) => draft.set(field, text),
        None => draft.clear(field),
    }
    let invoiced = ["WKZ-9050".to_owned()].into();
    let check = book.check(&draft, &Numbers::new(book.numbers()), &invoiced);
    Ok((check.problems, check.hints))
}

#[test]
fn test_check_finds_what_is_missing_or_wrong() -> Result<()> {
    assert_eq!(changed(EntryField::Ticket, None)?, (vec![], vec![]));
    let needed = [
        EntryField::Number,
        EntryField::Description,
        EntryField::Grants,
        EntryField::Currency,
        EntryField::Invoicing,
        EntryField::Kind,
        EntryField::Validity,
        EntryField::ContractYear,
        EntryField::From,
        EntryField::Until,
        EntryField::Supplier,
        EntryField::Organisation,
        EntryField::Contractor,
        EntryField::SapNumber,
        EntryField::Source,
    ];
    for field in needed {
        assert_eq!(
            changed(field, None)?.0,
            [EntryProblem::Missing(field)],
            "{field:?}"
        );
    }
    let wrong = [
        (EntryField::Number, "WKZ-954"),
        (EntryField::Number, "ABC-9054"),
        (EntryField::Grants, "much"),
        (EntryField::Validity, "sometimes"),
        (EntryField::From, "32.01.2026"),
        (EntryField::Currency, "euro"),
        (EntryField::SapNumber, "x7"),
        (EntryField::ContractYear, "26"),
    ];
    for (field, text) in wrong {
        assert_eq!(
            changed(field, Some(text))?.0,
            [EntryProblem::Unreadable(field)],
            "{text}"
        );
    }
    let used = changed(EntryField::Number, Some("WKZ-9010"))?.0;
    assert_eq!(used, [EntryProblem::Used("WKZ-9010".to_owned())]);
    assert_eq!(
        changed(EntryField::Until, Some("31.12.2025"))?.0,
        [EntryProblem::PeriodOrder]
    );
    let order = changed(EntryField::Grants, Some("from 20%: 3%, from 10%: 4%"))?.0;
    assert_eq!(order, [EntryProblem::LevelOrder]);
    let many = changed(
        EntryField::Grants,
        Some("from 1%: 1%, from 2%: 2%, from 3%: 3%"),
    )?
    .0;
    assert_eq!(many, [EntryProblem::TooManyLevels(2)]);
    let due = changed(EntryField::Invoicing, Some("one-off"))?.0;
    assert_eq!(due, [EntryProblem::Missing(EntryField::Due)]);
    let unsigned = changed(EntryField::Signed, Some("no"))?.0;
    assert_eq!(unsigned, [EntryProblem::DraftNumber]);
    let replaced = changed(EntryField::Replaces, Some("WKZ-9999"))?.0;
    assert_eq!(replaced, [EntryProblem::Unreadable(EntryField::Replaces)]);
    Ok(())
}

#[test]
fn test_check_points_out_what_is_unusual() -> Result<()> {
    let hint = |field, text| -> Result<Vec<EntryHint>> { Ok(changed(field, Some(text))?.1) };
    assert_eq!(
        hint(EntryField::Grants, "20%")?,
        [EntryHint::HighDiscount(Decimal::new(2, 1))]
    );
    let new = hint(EntryField::Identifier, "Wet")?;
    assert_eq!(new, [EntryHint::NewFigures("Wet".to_owned())]);
    let same = hint(EntryField::Description, "Marketing Discount")?;
    assert_eq!(same, [EntryHint::SameName("WKZ-9050".to_owned())]);
    let invoiced = hint(EntryField::Replaces, "WKZ-9050")?;
    assert_eq!(invoiced, [EntryHint::Invoiced("WKZ-9050".to_owned())]);
    assert_eq!(hint(EntryField::Replaces, "WKZ-9051")?, []);
    let book = book()?;
    for (from, until, hints) in [
        ("01.01.2027", "31.12.2027", vec![EntryHint::OtherYear(2026)]),
        ("01.01.2025", "31.12.2025", vec![EntryHint::OtherYear(2026)]),
        ("01.07.2025", "30.06.2027", vec![]),
    ] {
        let mut draft = draft()?;
        draft.set(EntryField::From, from);
        draft.set(EntryField::Until, until);
        let check = book.check(&draft, &Numbers::default(), &BTreeSet::new());
        assert_eq!(check.hints, hints, "{from}");
    }
    Ok(())
}

#[test]
fn test_problems_and_hints_are_said_in_words() {
    let problems = [
        (EntryProblem::Missing(EntryField::Kind), "Kind is missing."),
        (
            EntryProblem::Unreadable(EntryField::From),
            "Valid from cannot be read.",
        ),
        (EntryProblem::Used("W-1".to_owned()), "W-1 is already used."),
        (
            EntryProblem::InvoicedNumber("W-1".to_owned()),
            "W-1 was already invoiced this year, so only a condition with exactly the same name \
             can keep it. Take a new number.",
        ),
        (
            EntryProblem::Listed("W-1".to_owned()),
            "W-1 already gets other changes on this list. Remove those first.",
        ),
        (
            EntryProblem::DraftNumber,
            "Drafts have a Temp number, signed conditions have none.",
        ),
        (
            EntryProblem::LevelOrder,
            "The levels must start with the lowest.",
        ),
        (
            EntryProblem::TooManyLevels(10),
            "The workbook has room for 10 levels.",
        ),
        (
            EntryProblem::PeriodOrder,
            "The period ends before it starts.",
        ),
        (
            EntryProblem::Formula(3),
            "Column C is calculated by the template row.",
        ),
    ];
    for (problem, text) in problems {
        assert_eq!(problem.to_string(), text);
    }
    let hints = [
        (
            EntryHint::HighDiscount(Decimal::new(2, 1)),
            "20% is unusually high.",
        ),
        (
            EntryHint::NewFigures("Wet".to_owned()),
            "Manual Entries has no line \"Wet\" for this supplier, so the file gets one.",
        ),
        (
            EntryHint::TakesOver("W-1".to_owned(), 7),
            "W-1 stays: the new terms overwrite row 7, and no row is added.",
        ),
        (
            EntryHint::SameName("W-1".to_owned()),
            "W-1 has the same name. If only its terms changed, give this one its number.",
        ),
        (
            EntryHint::Invoiced("W-1".to_owned()),
            "SAP has postings of this year for W-1. Once cancelled, it counts for no quarter of \
             the year.",
        ),
        (
            EntryHint::OtherYear(2026),
            "The period is outside the workbook's year 2026.",
        ),
    ];
    for (hint, text) in hints {
        assert_eq!(hint.to_string(), text);
    }
}

#[test]
fn test_fields_have_a_lasting_code() {
    let codes: BTreeSet<_> = EntryField::ALL.iter().map(|field| field.code()).collect();
    assert_eq!(codes.len(), EntryField::ALL.len());
    for field in EntryField::ALL {
        assert_eq!(EntryField::from_code(field.code()), Some(field));
    }
    assert_eq!(EntryField::from_code("other"), None);
    let mut draft = EntryDraft::default();
    draft.set(EntryField::Currency, " EUR ");
    assert_eq!(
        draft.iter().collect::<Vec<_>>(),
        [(EntryField::Currency, "EUR")]
    );
}

#[test]
fn test_read_entry_book_needs_the_template_row() -> Result<()> {
    let cells = conditions(&ROWS);
    let last = cells.0.keys().map(|(row, _)| *row).max().context("empty")?;
    let without = Cells(
        cells
            .0
            .into_iter()
            .filter(|((row, _), _)| *row != last)
            .collect(),
    );
    assert!(read_entry_book(&without, &figures()).is_err());
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_parse_offer_reads_what_is_shown(
        steps in prop::collection::vec((1_i64..5_000, 1_i64..10_000), 1..8),
        in_amounts: bool,
        grants_amounts: bool,
        kind in 0_u8..3,
    ) {
        let mut from = Decimal::ZERO;
        let levels: Vec<Level> = steps.iter().map(|(step, discount)| {
            from += Decimal::new(*step, if in_amounts { 0 } else { 4 });
            let digits = if grants_amounts { 0 } else { 4 };
            Level { from: from.normalize(), discount: Decimal::new(*discount, digits).normalize() }
        }).collect();
        let first = Decimal::new(steps.first().map_or(1, |(_, discount)| *discount), 4);
        let offer = match kind {
            0 => Offer::Share(first),
            1 => Offer::Amount((first * Decimal::from(10_000)).normalize()),
            _ => Offer::Levels {
                levels_in: if in_amounts { Unit::Amount } else { Unit::Percent },
                discount_in: if grants_amounts { Unit::Amount } else { Unit::Percent },
                levels,
            },
        };
        let shown = offer.to_string();
        let read = parse_offer(&shown);
        prop_assert_eq!(read.map(|read| read.to_string()), Some(shown));
    }

    #[test]
    fn test_no_earlier_block_is_free_without_own_numbers(
        used in prop::collection::btree_set(1_u32..60, 0..50),
        count in 1_u32..6,
    ) {
        let name = |number: u32| format!("WKZ-{number:04}");
        let used: Vec<String> = used.into_iter().map(name).collect();
        let numbers = Numbers::new(used.iter().map(String::as_str));
        let mut firsts = (1_u32..).filter(|first| {
            (*first..first + count).all(|number| !numbers.has(&name(number)))
        });
        prop_assert_eq!(numbers.suggest("WKZ", &[], count), firsts.next().map(name));
    }

    #[test]
    fn test_suggested_numbers_are_free(
        used in prop::collection::btree_set(1_u32..60, 0..50),
        own in prop::collection::vec(1_u32..60, 0..4),
        count in 1_u32..6,
    ) {
        let name = |number: &u32| format!("WKZ-{number:04}");
        let used: Vec<String> = used.iter().map(name).collect();
        let own: Vec<String> = own.iter().map(name).collect();
        let numbers = Numbers::new(used.iter().map(String::as_str));
        let own: Vec<&str> = own.iter().map(String::as_str).collect();
        let first = numbers.suggest("WKZ", &own, count);
        prop_assert!(first.is_some());
        let first: u32 = first.and_then(|first| first.strip_prefix("WKZ-")?.parse().ok()).unwrap_or_default();
        for number in first..first + count {
            prop_assert!(!numbers.has(&name(&number)), "{number}");
        }
    }
}

/// Elm has one number, Cork has two.
fn known() -> Result<KnownSuppliers> {
    let mut known = KnownSuppliers::default();
    known.add(&Cells::new(
        1,
        &[
            &["Supplier (manual)", "SAP No.", "Contractor", "Pur. Org."],
            &["Acme", "88", "Other AG", "other"],
            &["Elm", "9100", "Shop AG", "shop"],
            &["Cork", "9200", "Shop AG", "shop"],
            &["Cork", "9201", "Shop AG", "shop"],
        ],
    ))?;
    Ok(known)
}

#[test]
fn test_empty_draft_knows_suppliers_without_rows() -> Result<()> {
    let book = book()?.with_suppliers(known()?);
    let own = |supplier: &str| {
        let draft = book.empty_draft(supplier);
        [
            EntryField::Organisation,
            EntryField::Contractor,
            EntryField::SapNumber,
        ]
        .map(|field| draft.get(field).unwrap_or_default().to_owned())
    };
    assert_eq!(own("Acme"), ["shop", "Shop AG", "77"], "its rows count");
    assert_eq!(own("Elm"), ["shop", "Shop AG", "9100"]);
    assert_eq!(own("Cork"), ["shop", "Shop AG", ""], "two numbers");
    assert_eq!(own("Dune"), ["", "", ""]);
    Ok(())
}

#[test]
fn test_supplier_values_offer_no_number_of_others() -> Result<()> {
    let book = book()?.with_suppliers(known()?);
    let sap = EntryField::SapNumber;
    assert_eq!(book.supplier_values("Acme", sap), ["77"]);
    assert_eq!(book.supplier_values("Cork", sap), ["9200", "9201"]);
    assert_eq!(book.supplier_values("Dune", sap), [""; 0]);
    assert_eq!(
        book.supplier_values("Dune", EntryField::Contractor),
        ["Shop AG"],
        "one of those in use"
    );
    assert_eq!(book.all_suppliers(), ["Acme", "Bolt", "Cork", "Elm"]);
    Ok(())
}

#[test]
fn test_supplier_named_finds_suppliers_without_rows() -> Result<()> {
    let book = book()?.with_suppliers(known()?);
    for (name, supplier) in [
        ("Acme Ltd.", Some("Acme")),
        ("elm", Some("Elm")),
        ("Cork Ltd.", Some("Cork")),
        ("Dune", None),
    ] {
        assert_eq!(book.supplier_named(name), supplier, "{name}");
    }
    Ok(())
}
