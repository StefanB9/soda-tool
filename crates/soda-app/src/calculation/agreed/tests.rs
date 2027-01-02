use anyhow::{Context, Result, anyhow};
use soda_core::{Agreements, Calculation, Linked, Quarter};
use soda_store::{AgreementId, Offers, Recorded};

use super::{
    super::tests::{condition, number},
    *,
};

fn group(members: &[&str], levels: &[&str]) -> LevelGroup {
    LevelGroup {
        members: members.iter().map(ToString::to_string).collect(),
        currency: "EUR".to_owned(),
        levels: levels.iter().map(|level| number(level)).collect(),
    }
}

fn maximum(members: &[&str], amount: &str) -> Maximum {
    Maximum {
        members: members.iter().map(ToString::to_string).collect(),
        currency: "EUR".to_owned(),
        amount: number(amount),
    }
}

/// Four conditions, each 2% on 1000 and 3.25% from 2000 on. The formulas
/// link W-1 with W-2 and W-3 with W-4, whose levels are growth.
fn list(recorded: Recorded) -> Result<CalculationList> {
    let mut conditions = ["W-1", "W-2", "W-3", "W-4"].map(|id| condition(id, "20"));
    for terms in conditions
        .iter_mut()
        .skip(2)
        .filter_map(|one| one.terms.as_mut())
    {
        terms.levels_in = Unit::Percent;
    }
    let total = Total {
        row: 9,
        counts: true,
        volume: Some(number("1500")),
        last_year: None,
    };
    let calculation = Calculation {
        conditions: conditions.into(),
        rates: [("EUR".to_owned(), Decimal::ONE)].into(),
        linked: vec![
            Linked {
                group: group(&["W-1", "W-2"], &["0", "2000"]),
                total: Some(total),
            },
            Linked {
                group: group(&["W-3", "W-4"], &["0", "0.125"]),
                total: None,
            },
        ],
        ..Calculation::default()
    };
    let today = Quarter::new(2026, 3).context("a valid quarter")?;
    Ok(CalculationList::new(
        calculation,
        today,
        Vec::new(),
        recorded,
    ))
}

fn form(conditions: &str, amounts: &str) -> Form {
    Form {
        conditions: conditions.to_owned(),
        currency: "EUR".to_owned(),
        amounts: amounts.to_owned(),
    }
}

#[test]
fn test_entries_suggest_what_is_not_recorded() -> Result<()> {
    let entries = list(Recorded::default())?.entries();
    let [first, second] = entries.as_slice() else {
        anyhow::bail!("other entries: {entries:?}");
    };
    assert_eq!((first.kind, first.id), (Kind::Levels, None));
    assert_eq!(first.form, form("W-1, W-2", "0; 2,000"));
    assert_eq!(first.supplier, "Acme");
    assert_eq!(first.total.as_ref().map(|total| total.row), Some(9));
    assert_eq!(second.form, form("W-3, W-4", "0%; 12.5%"));
    let recorded = Recorded {
        groups: vec![(7, group(&["W-2", "W-1"], &["1.5"]))],
        maximums: vec![(3, maximum(&["W-4"], "1234567.5"))],
        ..Recorded::default()
    };
    let entries = list(recorded)?.entries();
    let found: Vec<_> = entries
        .iter()
        .map(|entry| (entry.kind, entry.id, entry.form.amounts.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (Kind::Levels, None, "0%; 12.5%"),
            (Kind::Levels, Some(7), "1.5"),
            (Kind::Maximum, Some(3), "1,234,567.5"),
        ]
    );
    let total = entries.get(1).and_then(|entry| entry.total.as_ref());
    assert!(total.is_some(), "Excel's total stays known");
    Ok(())
}

#[test]
fn test_read_understands_its_own_texts() -> Result<()> {
    let list = list(Recorded::default())?;
    for entry in list.entries() {
        let agreed = list
            .read(entry.kind, &entry.form)
            .map_err(|text| anyhow!(text))?;
        let expected = |one: &LevelGroup| agreed == Agreed::Levels(one.clone());
        assert!(
            list.calculation
                .linked
                .iter()
                .any(|one| expected(&one.group))
        );
    }
    let read = |text: &str| list.read(Kind::Maximum, &form(" W-1 ,W-2,", text));
    for (text, amount) in [
        ("230,000", "230000"),
        ("230000.50", "230000.5"),
        (" 5 ", "5"),
    ] {
        let expected = Agreed::Maximum(maximum(&["W-1", "W-2"], amount));
        assert_eq!(read(text), Ok(expected), "{text}");
    }
    Ok(())
}

#[test]
fn test_read_says_what_is_wrong() -> Result<()> {
    let list = list(Recorded::default())?;
    let levels = |conditions, amounts| list.read(Kind::Levels, &form(conditions, amounts));
    let maximum = |amounts| list.read(Kind::Maximum, &form("W-1", amounts));
    for (result, part) in [
        (levels("W-1, W-9", "1; 2"), "W-9"),
        (levels("W-1", "1; 2"), "at least two"),
        (levels("W-1, W-2", ""), "level"),
        (levels("W-1, W-2", "2; 1"), "lowest"),
        (levels("W-1, W-2", "1; x"), "\"x\""),
        (levels("W-1, W-2", "1"), "2 levels"),
        (levels("W-1, W-2", "1%; 2%"), "%"),
        (levels("W-3, W-4", "1; 2"), "%"),
        (levels("W-1, W-3", "1; 2"), "growth"),
        (maximum(""), "maximum"),
        (maximum("-5"), "maximum"),
        // These could mean thousands or decimals.
        (maximum("230.000"), "\"230.000\""),
        (maximum("2,5"), "\"2,5\""),
        (maximum("1.234.567"), "\"1.234.567\""),
        (list.read(Kind::Maximum, &form("", "5")), "condition"),
    ] {
        let text = result.err().with_context(|| format!("accepted: {part}"))?;
        assert!(text.contains(part), "{text}");
    }
    let currency = Form {
        currency: "CHF".to_owned(),
        ..form("W-1", "5")
    };
    let text = list
        .read(Kind::Maximum, &currency)
        .err()
        .context("accepted")?;
    assert!(text.contains("CHF"), "{text}");
    Ok(())
}

#[test]
fn test_preview_applies_an_agreement_in_place_of_the_old_one() -> Result<()> {
    let recorded = Recorded {
        maximums: vec![(3, maximum(&["W-1"], "5"))],
        ..Recorded::default()
    };
    let list = list(recorded)?;
    let values = |found: Vec<Calculated>| -> Vec<Option<Decimal>> {
        let value = |one: &Calculated| one.app.as_ref().ok().and_then(|app| app.value);
        found.iter().map(value).collect()
    };
    let levels = Agreed::Levels(group(&["W-1", "W-2"], &["0", "2000"]));
    let expected = [Some(number("5")), Some(number("32.5"))];
    assert_eq!(values(list.preview(&levels, None)), expected);
    let higher = Agreed::Maximum(maximum(&["W-1"], "8"));
    assert_eq!(values(list.preview(&higher, Some(3))), [Some(number("8"))]);
    assert_eq!(values(list.preview(&higher, None)), [Some(number("5"))]);
    assert_eq!(
        list.recorded.agreements(),
        Agreements {
            maximums: vec![maximum(&["W-1"], "5")],
            ..Agreements::default()
        }
    );
    Ok(())
}

/// The same with W-2 and W-4 in USD, 2 for a euro.
fn mixed(recorded: Recorded) -> Result<CalculationList> {
    let mut list = list(Recorded::default())?;
    let calculation = &mut list.calculation;
    calculation.rates.insert("USD".to_owned(), number("2"));
    for one in calculation.conditions.iter_mut().skip(1).step_by(2) {
        "USD".clone_into(&mut one.currency);
        one.rate = Some(number("2"));
    }
    list.set_recorded(recorded);
    Ok(list)
}

fn rate(year: u16, rate: &str) -> YearRate {
    YearRate {
        year,
        currency: "USD".to_owned(),
        rate: number(rate),
    }
}

#[test]
fn test_offers_name_conditions_the_workbook_lacks() -> Result<()> {
    let mut list = list(Recorded::default())?;
    assert_eq!(list.offers(), []);
    list.set_offers(Offers {
        year: 2025,
        groups: vec![
            (1, group(&["W-1", "W-9"], &["0", "2000"])),
            (2, group(&["W-7", "W-8"], &["0", "0.05"])),
        ],
        maximums: vec![(1, maximum(&["W-2"], "5000"))],
    });
    let offers = list.offers();
    let [first, second, third] = offers.as_slice() else {
        anyhow::bail!("{offers:?}");
    };
    assert_eq!(
        (first.id, first.kind),
        (AgreementId::Levels(1), Kind::Levels)
    );
    assert_eq!(first.missing, ["W-9"]);
    assert_eq!(first.form, form("W-1, W-9", "0; 2,000"));
    assert_eq!(
        second.form.amounts, "0%; 5%",
        "growth, although nobody knows them"
    );
    assert_eq!(third.id, AgreementId::Maximum(1));
    assert_eq!(third.missing, Vec::<String>::new());
    assert_eq!(list.offered_year(), 2025);
    Ok(())
}

#[test]
fn test_entries_ask_for_last_years_rate_where_growth_needs_it() -> Result<()> {
    let rates = |list: &CalculationList| -> Vec<(Option<i64>, String, String)> {
        let entries = list.entries().into_iter();
        let rates = entries.filter(|entry| entry.kind == Kind::Rate);
        rates
            .map(|entry| (entry.id, entry.form.currency, entry.form.amounts))
            .collect()
    };
    assert_eq!(rates(&list(Recorded::default())?), [], "only euros");
    let usd = |id, rate: &str| vec![(id, "USD".to_owned(), rate.to_owned())];
    let growth = Agreed::Levels(group(&["W-3", "W-4"], &["0", "0.125"]));
    let amounts = Agreed::Levels(group(&["W-1", "W-2"], &["0", "2000"]));
    let before = Recorded {
        rates: vec![(1, rate(2024, "1.08"))],
        ..Recorded::default()
    };
    let found = mixed(before)?;
    assert_eq!(rates(&found), usd(None, ""), "that was the year before");
    assert_eq!(found.missing_rates(&growth), ["USD"]);
    assert!(
        found.missing_rates(&amounts).is_empty(),
        "growth plays no part"
    );
    let known = Recorded {
        rates: vec![(1, rate(2024, "1.08")), (2, rate(2025, "1.23456"))],
        ..Recorded::default()
    };
    let found = mixed(known)?;
    assert_eq!(rates(&found), usd(Some(2), "1.23456"));
    assert_eq!(found.missing_rates(&growth), [""; 0]);
    Ok(())
}

#[test]
fn test_read_takes_a_rate_of_last_year() -> Result<()> {
    let list = mixed(Recorded::default())?;
    let read = |text: &str| {
        let form = Form {
            conditions: String::new(),
            currency: "USD".to_owned(),
            amounts: text.to_owned(),
        };
        list.read(Kind::Rate, &form)
    };
    // Three decimals are no thousands here.
    for text in ["1.23456", " 1.129 "] {
        assert_eq!(read(text), Ok(Agreed::Rate(rate(2025, text.trim()))));
    }
    for text in ["", "0", "-1", "1,129", "x"] {
        let problem = read(text)
            .err()
            .with_context(|| format!("accepted: {text}"))?;
        assert!(problem.contains("rate"), "{problem}");
    }
    Ok(())
}

#[test]
fn test_preview_shows_what_a_rate_changes() -> Result<()> {
    let recorded = Recorded {
        groups: vec![(1, group(&["W-3", "W-4"], &["0", "0.125"]))],
        rates: vec![(2, rate(2025, "4"))],
        ..Recorded::default()
    };
    let list = mixed(recorded)?;
    let last_year = |text: &str| -> Result<Decimal> {
        let found = list.preview(&Agreed::Rate(rate(2025, text)), Some(2));
        let ids: Vec<&str> = found.iter().map(|one| one.id.as_str()).collect();
        assert_eq!(ids, ["W-3", "W-4"]);
        let terms = found.first().and_then(|one| one.terms.as_ref());
        Ok(terms
            .and_then(|one| one.combined)
            .context("not combined")?
            .last_year)
    };
    assert!(last_year("1.25")? > last_year("2")?);
    Ok(())
}
