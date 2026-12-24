use anyhow::{Context, Result, anyhow};
use soda_core::{Agreements, Calculation, Linked, Quarter};
use soda_store::Recorded;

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
        groups: Vec::new(),
        maximums: vec![(3, maximum(&["W-1"], "5"))],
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
            groups: Vec::new(),
            maximums: vec![maximum(&["W-1"], "5")],
        }
    );
    Ok(())
}
