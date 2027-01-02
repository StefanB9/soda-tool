use proptest::prelude::*;

use super::*;

fn month(number: u8) -> Result<Month> {
    Month::new(2026, number).context("a valid month")
}

const IFRS: Counts = Counts {
    ifrs: true,
    hgb: false,
};

fn adjustment(reason: &str) -> Adjustment {
    Adjustment {
        id: 0,
        company: "10".to_owned(),
        kind: OutputKind::Service,
        supplier: "Acme".to_owned(),
        amount: Decimal::new(-1250, 2),
        counts: IFRS,
        reason: reason.to_owned(),
    }
}

fn reasons(adjustments: &[Adjustment]) -> Vec<String> {
    let reason = |adjustment: &'_ Adjustment| adjustment.reason.clone();
    adjustments.iter().map(reason).collect()
}

#[test]
fn test_cut_off_belongs_to_a_closing() -> Result<()> {
    let store = Store::in_memory()?;
    store.save_cut_off(month(9)?, Some(20_730))?;
    store.save_cut_off(month(9)?, Some(20_731))?;
    assert_eq!(store.cut_off(month(9)?)?, Some(20_731));
    assert_eq!(store.cut_off(month(6)?)?, None);
    store.save_cut_off(month(9)?, None)?;
    assert_eq!(store.cut_off(month(9)?)?, None);
    Ok(())
}

#[test]
fn test_accrual_decisions_belong_to_a_closing() -> Result<()> {
    let store = Store::in_memory()?;
    let decision = |note: &str| AccrualDecision {
        counts: IFRS,
        note: note.to_owned(),
    };
    store.save_accrual_decision(month(3)?, "draft|W-1", &decision("old"))?;
    store.save_accrual_decision(month(6)?, "draft|W-1", &decision("first"))?;
    store.save_accrual_decision(month(6)?, "draft|W-1", &decision("second"))?;
    let known = store.accrual_decisions(month(6)?)?;
    assert_eq!(known.get("draft|W-1"), Some(&decision("second")));
    assert_eq!(known.len(), 1);
    assert_eq!(store.accrual_decisions(month(9)?)?, BTreeMap::new());
    let notes = store.earlier_accrual_notes(month(9)?)?;
    assert_eq!(notes.get("draft|W-1").map(String::as_str), Some("second"));
    assert_eq!(store.earlier_accrual_notes(month(3)?)?, BTreeMap::new());
    Ok(())
}

#[test]
fn test_adjustments_are_asked_about_in_the_next_closing() -> Result<()> {
    let store = Store::in_memory()?;
    for reason in ["risk", "typing error", "dispute"] {
        store.add_adjustment(month(6)?, &adjustment(reason))?;
    }
    let first = store.adjustments(month(6)?)?;
    let [risk, mistake, dispute] = first.as_slice() else {
        anyhow::bail!("{first:?}");
    };
    let expected = Adjustment {
        id: risk.id,
        ..adjustment("risk")
    };
    assert_eq!(*risk, expected);
    store.remove_adjustment(mistake.id)?;
    let asked = store.earlier_adjustments(month(9)?)?;
    assert_eq!(reasons(&asked), ["risk", "dispute"]);
    assert_eq!(store.adjustments(month(9)?)?, [], "nobody confirmed them");
    store.answer_adjustment(month(9)?, risk, true)?;
    store.answer_adjustment(month(9)?, dispute, false)?;
    assert_eq!(reasons(&store.adjustments(month(9)?)?), ["risk"]);
    assert_eq!(store.earlier_adjustments(month(9)?)?, []);
    assert_eq!(reasons(&store.earlier_adjustments(month(12)?)?), ["risk"]);
    assert_eq!(store.earlier_adjustments(month(6)?)?, []);
    for confirmed in store.adjustments(month(9)?)? {
        store.remove_adjustment(confirmed.id)?;
    }
    assert_eq!(reasons(&store.earlier_adjustments(month(9)?)?), ["risk"]);
    Ok(())
}

#[test]
fn test_accrual_accounts_are_kept() -> Result<()> {
    let store = Store::in_memory()?;
    assert_eq!(store.accrual_accounts()?, Accounts::default());
    let accounts = Accounts {
        price_reduction: "81".to_owned(),
        service: "82".to_owned(),
    };
    store.save_accrual_accounts(&accounts)?;
    assert_eq!(store.accrual_accounts()?, accounts);
    Ok(())
}

#[test]
fn test_last_accrual_file_is_the_newest_of_its_month() -> Result<()> {
    let mut store = Store::in_memory()?;
    assert_eq!(store.last_accrual_file(month(9)?)?, None);
    let file = |name: &str, number| {
        Ok::<_, anyhow::Error>(AccrualFile {
            name: name.to_owned(),
            month: month(number)?,
            day: 20_000,
            lines: vec![],
        })
    };
    for (name, number) in [("fast.xlsx", 9), ("final.xlsx", 9), ("next.xlsx", 12)] {
        store.save_accrual_file(&file(name, number)?)?;
    }
    let last = store.last_accrual_file(month(9)?)?;
    assert_eq!(last, Some(file("final.xlsx", 9)?));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_accrual_file_comes_back_as_saved(
        amounts in prop::collection::btree_map("[a-z|]{1,8}", (any::<i64>(), any::<i64>()), 0..6)
    ) {
        let lines = amounts
            .into_iter()
            .map(|(key, (ifrs, hgb))| KeptLine {
                key,
                supplier: "Acme".to_owned(),
                totals: Totals {
                    ifrs: Decimal::new(ifrs, 2),
                    hgb: Decimal::new(hgb, 2),
                },
            })
            .collect();
        let failed = |error: anyhow::Error| TestCaseError::fail(error.to_string());
        let month = month(9).map_err(failed)?;
        let file = AccrualFile { name: "a.xlsx".to_owned(), month, day: 1, lines };
        let mut store = Store::in_memory().map_err(failed)?;
        store.save_accrual_file(&file).map_err(failed)?;
        prop_assert_eq!(store.last_accrual_file(month).map_err(failed)?, Some(file));
    }
}
