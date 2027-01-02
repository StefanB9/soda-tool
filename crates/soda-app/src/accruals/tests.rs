use rust_decimal::Decimal;
use soda_core::{OutputKind, Totals};

use super::{
    files::{accrual_bytes, open_accruals, write_accruals},
    *,
};
use crate::{
    calculating::test_support::{output_book, output_book_without_q3},
    invoices::{
        read_postings,
        test_support::{dated_sap_file, sap_file},
    },
};

fn september() -> Result<Month> {
    Month::new(2026, 9).context("September")
}

/// Two conditions that earned 12 EUR each; SAP has 12 and 6 of them.
fn list(store: &Store) -> Result<AccrualList> {
    let bytes = output_book(&[["W-1", "", "6", "6"], ["W-2", "Service", "6", ""]])?;
    let opened = open_accruals(bytes, september()?.quarter())?;
    AccrualList::open(opened, store)
}

fn tick(note: &str) -> AccrualDecision {
    AccrualDecision {
        counts: Counts {
            ifrs: true,
            hgb: false,
        },
        note: note.to_owned(),
    }
}

fn accounts() -> Accounts {
    Accounts {
        price_reduction: "81".to_owned(),
        service: "82".to_owned(),
    }
}

fn total(list: &AccrualList) -> Totals {
    list.totals().total()
}

fn totals(ifrs: i64, hgb: i64) -> Totals {
    Totals {
        ifrs: ifrs.into(),
        hgb: hgb.into(),
    }
}

#[test]
fn test_accrual_list_accrues_what_is_not_invoiced() -> Result<()> {
    let store = Store::in_memory()?;
    let mut list = list(&store)?;
    assert_eq!(total(&list), totals(6, 6));
    assert_eq!(list.count(AccrualTab::Conditions), 2);
    assert_eq!(list.shown(AccrualTab::Conditions, "w-2").len(), 1);
    assert_eq!(list.count(AccrualTab::Summary), 1);
    // In the first half of the year both are invoiced.
    let june = Month::new(2026, 6).context("June")?;
    list.set(Remembered::read(&store, june)?, june);
    assert_eq!(total(&list), totals(0, 0));
    assert_eq!(list.quarters().len(), 3);
    Ok(())
}

#[test]
fn test_accrual_list_starts_with_what_needs_attention() -> Result<()> {
    let store = Store::in_memory()?;
    let mut list = list(&store)?;
    let line = list.line(0).context("no line")?.clone();
    let with = |supplier: &str, ifrs: Option<i64>| {
        let mut line = line.clone();
        line.supplier = supplier.to_owned();
        line.invoiced = Decimal::ZERO;
        line.earned.ifrs = ifrs.map(Decimal::from);
        line
    };
    list.closing.lines = vec![
        with("bolt", Some(5)),
        with("Dune", Some(-9)),
        with("ACME", None),
        with("Echo", Some(7)),
    ];
    assert_eq!(list.shown(AccrualTab::Conditions, ""), [2, 1, 3, 0]);
    let suppliers: Vec<_> = list
        .summary("")
        .into_iter()
        .map(|line| line.supplier)
        .collect();
    assert_eq!(suppliers, ["ACME", "bolt", "Dune", "Echo"]);
    Ok(())
}

#[test]
fn test_accrual_list_counts_a_ticked_estimate() -> Result<()> {
    let store = Store::in_memory()?;
    let first = list(&store)?;
    let shown = first.shown(AccrualTab::Estimates, "");
    let line = shown.first().and_then(|index| first.line(*index));
    let key = line.context("no estimate")?.key.clone();
    store.save_accrual_decision(september()?, &key, &tick("agreed by mail"))?;
    let ticked = list(&store)?;
    // 9 months of 40 EUR a year.
    assert_eq!(total(&ticked), totals(36, 6));
    assert_eq!(ticked.decision(&key), tick("agreed by mail"));
    let december = Month::new(2026, 12).context("December")?;
    let later = Remembered::read(&store, december)?;
    let mut ticked = ticked;
    ticked.set(later, december);
    let reminder = ticked.decision(&key);
    assert_eq!(reminder.counts, Counts::default(), "it is asked again");
    assert_eq!(reminder.note, "agreed by mail");
    Ok(())
}

#[test]
fn test_accrual_list_estimates_missing_purchases() -> Result<()> {
    let store = Store::in_memory()?;
    let bytes = output_book_without_q3(&[["W-1", "", "0", ""], ["W-2", "", "0", ""]])?;
    let opened = open_accruals(bytes, september()?.quarter())?;
    let mut list = AccrualList::open(opened, &store)?;
    // 2% of 1000 a year: 300 were bought, and 250 are expected in Q3. 6 are
    // invoiced for each of the two.
    assert_eq!(total(&list), totals(10, 0));
    assert_eq!(list.count(AccrualTab::Missing), 1);
    assert_eq!(list.missing("bolt"), []);
    let (_, one) = *list.missing("acme").first().context("nothing is missing")?;
    assert_eq!((one.since.number(), one.conditions), (3, 2));
    assert_eq!(one.amount, Decimal::from(10));
    let key = list.key(AccrualTab::Missing, 0).context("no key")?;
    store.save_accrual_decision(september()?, &key, &tick("delisted in July"))?;
    list.set(Remembered::read(&store, september()?)?, september()?);
    assert_eq!(total(&list), totals(0, 0));
    assert_eq!(list.count(AccrualTab::Missing), 1, "it can be undone");
    Ok(())
}

#[test]
fn test_accrual_file_is_remembered_and_compared() -> Result<()> {
    let dir = crate::book::test_support::TempDir::new("write-accruals")?;
    let mut store = Store::in_memory()?;
    let first = list(&store)?;
    let missing = first.order(Accounts::default(), 1);
    assert!(accrual_bytes(&missing).is_err(), "no accounts");
    let order = first.order(accounts(), 1);
    let bytes = accrual_bytes(&order)?;
    let (path, file) = write_accruals(&order, &bytes, dir.path())?;
    assert!(path.exists());
    assert_eq!(file.name, "Accruals_2026_09.xlsx");
    store.save_accrual_file(&file)?;
    let adjustment = Adjustment {
        id: 0,
        company: "10".to_owned(),
        kind: OutputKind::Service,
        supplier: "Acme".to_owned(),
        amount: Decimal::from(-2),
        counts: Counts {
            ifrs: true,
            hgb: true,
        },
        reason: "risk".to_owned(),
    };
    store.add_adjustment(september()?, &adjustment)?;
    let second = list(&store)?;
    assert_eq!(total(&second), totals(4, 4));
    let [change] = second.changes("")[..] else {
        anyhow::bail!("{:?}", second.changes(""));
    };
    assert_eq!(
        (change.before, change.after),
        (totals(0, 0), totals(-2, -2))
    );
    let order = second.order(accounts(), 1);
    let (_, file) = write_accruals(&order, &accrual_bytes(&order)?, dir.path())?;
    assert_eq!(file.name, "Accruals_2026_09 (2).xlsx");
    Ok(())
}

#[test]
fn test_typed_amount_refuses_what_is_ambiguous() {
    let read = |text| typed_amount(text).map(|amount| amount.to_string());
    for (text, amount) in [
        ("1234567", "1234567"),
        (" -7000 ", "-7000"),
        ("12.5", "12.5"),
        ("12,50", "12.50"),
        ("+3", "3"),
    ] {
        assert_eq!(read(text).as_deref(), Some(amount));
    }
    for text in [
        "", "-", "1.000", "1,000", "1.000,50", "5 000", "0", "x", "1.", ".5",
    ] {
        assert_eq!(read(text), None, "{text}");
    }
}

#[test]
fn test_accrual_list_stops_at_the_cut_off() -> Result<()> {
    let dir = crate::book::test_support::TempDir::new("cut-off")?;
    let mut store = Store::in_memory()?;
    let (september_30, october_5) = (46_295, 46_300);
    let postings = [
        ("W-1/26Q1", -2, september_30),
        ("W-1/26Q2", -6, september_30),
        ("W-1/26Q2", 2, october_5),
        ("W-2/26Q3", -7, october_5),
        ("W-9/26Q4", -1, october_5),
    ];
    let path = dir.file("sap.xlsx", &dated_sap_file(&postings)?)?;
    store.save_sap(&read_postings(&path)?)?;
    let first = list(&store)?;
    // 24 are earned; the correction of 2 came too late.
    assert_eq!(total(&first), totals(16, 16));
    let later: Vec<_> = first
        .later("")
        .iter()
        .map(|line| {
            (
                line.posting.condition.as_str(),
                line.supplier.as_str(),
                line.is_correction,
            )
        })
        .collect();
    assert_eq!(later, [("W-1", "Acme", true), ("W-2", "Acme", false)]);
    assert_eq!(first.later("w-2").len(), 1);
    assert_eq!(first.count(AccrualTab::Later), 2);
    let day = first.cut_off().context("no cut-off")?.day;
    assert_eq!(day, 20_726);
    store.save_cut_off(september()?, Some(day + 5))?;
    let second = list(&store)?;
    assert_eq!(total(&second), totals(11, 11));
    assert_eq!(second.count(AccrualTab::Later), 0);
    assert!(!second.cut_off().context("no cut-off")?.is_short());
    Ok(())
}

#[test]
fn test_accrual_list_shows_strangers_that_were_reversed_later() -> Result<()> {
    let dir = crate::book::test_support::TempDir::new("reversed")?;
    let mut store = Store::in_memory()?;
    let postings = [("W-9/26Q2", -6, 46_290), ("W-9/26Q2", 6, 46_300)];
    let path = dir.file("sap.xlsx", &dated_sap_file(&postings)?)?;
    store.save_sap(&read_postings(&path)?)?;
    let first = list(&store)?;
    let strangers = first.strangers();
    let [only] = strangers.as_slice() else {
        anyhow::bail!("{strangers:?}");
    };
    assert_eq!(
        (only.condition.as_str(), only.euros),
        ("W-9", Decimal::from(6))
    );
    // It was split, so the books had the invoice under the old number.
    let link = SplitLink {
        from: "W-9".to_owned(),
        quarter: Quarter::new(2026, 2).context("Q2")?,
        to: "W-1".to_owned(),
        note: "split".to_owned(),
    };
    assert_eq!(first.problem(&link), None);
    let before = total(&first);
    store.save_split_link(&link)?;
    let linked = list(&store)?;
    assert_eq!(linked.strangers(), []);
    assert_eq!(before.ifrs - total(&linked).ifrs, Decimal::from(6));
    let day = first.cut_off().context("no cut-off")?.day;
    store.save_cut_off(september()?, Some(day + 5))?;
    assert_eq!(total(&list(&store)?), before, "both count");
    Ok(())
}

#[test]
fn test_accrual_list_takes_the_invoices_from_sap() -> Result<()> {
    let dir = crate::book::test_support::TempDir::new("accrual-sap")?;
    let mut store = Store::in_memory()?;
    // The workbook says that 12 and 6 are invoiced; SAP knows more.
    let postings = [
        ("W-1/26Q1", -2),
        ("W-1/26Q2", -4),
        ("W-9/26Q3", -6),
        ("W-2/26Q1", -2),
        ("Bonus Q3", -30),
    ];
    let path = dir.file("sap.xlsx", &sap_file(&postings)?)?;
    store.save_sap(&read_postings(&path)?)?;
    let first = list(&store)?;
    // W-1 lacks Q3; W-2 lacks Q2 and Q3.
    assert_eq!(first.totals().to_invoice, totals(16, 16));
    assert_eq!(first.totals().accrual, totals(0, 0));
    let third = september()?.quarter();
    let link = SplitLink {
        from: "W-9".to_owned(),
        quarter: third,
        to: "W-1".to_owned(),
        note: "split".to_owned(),
    };
    assert_eq!(first.problem(&link), None);
    store.save_split_link(&link)?;
    let linked = list(&store)?;
    assert_eq!(linked.totals().to_invoice, totals(10, 10));
    let postings = linked.invoices().postings().context("no postings")?;
    assert_eq!(postings.accrued(third).len(), 1);
    Ok(())
}
