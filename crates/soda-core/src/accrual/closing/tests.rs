use anyhow::{Context, Result};
use proptest::prelude::*;

use super::*;
use crate::{
    accrual::Missing,
    output::{
        OutputCell, OutputSheet,
        tests::{book, line},
    },
    sap::CutOff,
};

fn number(text: &str) -> Decimal {
    text.parse().unwrap_or_default()
}

fn both(ifrs: &str, hgb: &str) -> Earned {
    Earned {
        ifrs: Some(number(ifrs)),
        hgb: Some(number(hgb)),
    }
}

fn accrual(condition: usize, signed: bool, ifrs: &str, hgb: &str, invoiced: &str) -> Accrual {
    Accrual {
        condition,
        signed,
        earned: both(ifrs, hgb),
        missing: None,
        due: None,
        invoiced: number(invoiced),
    }
}

fn estimate(expected: &str, reduction: Option<&str>) -> Estimate {
    Estimate {
        supplier: "Bolt".to_owned(),
        contractor: "Shop AG".to_owned(),
        status: "signed".to_owned(),
        missing: number(expected),
        reduction: reduction.map(number),
    }
}

fn decision(counts: Counts) -> Decision {
    Decision {
        counts,
        note: "as agreed".to_owned(),
    }
}

const ALL: Counts = Counts {
    ifrs: true,
    hgb: true,
};
const IFRS: Counts = Counts {
    ifrs: true,
    hgb: false,
};

/// A closing for September 2026 with two conditions, a draft and what else
/// is given.
fn closing(
    accruals: &[Accrual],
    proposals: &Proposals,
    decisions: &[(&str, Decision)],
    adjustments: &[Adjustment],
) -> Result<Closing> {
    let book = book(&[
        line(&[]),
        line(&[("Condition ID", "W-2"), ("Considered as…", "Service")]),
    ])?;
    let decisions = decisions
        .iter()
        .map(|(key, decision)| ((*key).to_owned(), decision.clone()))
        .collect();
    let month = Month::new(2026, 9).context("September")?;
    Ok(Closing::new(
        &book,
        accruals,
        proposals,
        &decisions,
        adjustments,
        month,
    ))
}

fn totals(closing: &Closing) -> (Decimal, Decimal) {
    closing
        .summary()
        .iter()
        .fold(Default::default(), |(ifrs, hgb), line| {
            let total = line.parts.total();
            (ifrs + total.ifrs, hgb + total.hgb)
        })
}

#[test]
fn test_closing_counts_signed_conditions_only() -> Result<()> {
    let accruals = [
        accrual(0, true, "12", "6", "2"),
        accrual(1, false, "50", "50", "0"),
    ];
    let open = closing(&accruals, &Proposals::default(), &[], &[])?;
    assert_eq!(totals(&open), (number("10"), number("4")));
    let [signed, draft] = open.lines.as_slice() else {
        anyhow::bail!("{:?}", open.lines);
    };
    assert_eq!(
        (signed.source, draft.source),
        (Source::Condition, Source::Draft)
    );
    assert_eq!(draft.counts, Counts::default());
    let ticked = [("draft|W-2", decision(IFRS))];
    let open = closing(&accruals, &Proposals::default(), &ticked, &[])?;
    assert_eq!(totals(&open), (number("60"), number("4")));
    Ok(())
}

#[test]
fn test_closing_parts_what_is_due_from_what_is_not() -> Result<()> {
    let parts = |earned: &str, due: Option<&str>, invoiced: &str| {
        let one = Accrual {
            due: due.map(number),
            ..accrual(0, true, earned, earned, invoiced)
        };
        let open = closing(&[one], &Proposals::default(), &[], &[])?;
        let parts = open.lines.first().context("no line")?.parts();
        Ok::<_, anyhow::Error>((parts.to_invoice.ifrs, parts.accrual.ifrs))
    };
    for (earned, due, invoiced, to_invoice, accrual) in [
        ("12", Some("10"), "0", "10", "2"),
        ("12", Some("10"), "10", "0", "2"),
        ("12", None, "2", "0", "10"),
        // Due in advance: only what is earned can be booked.
        ("12", Some("30"), "0", "12", "0"),
        ("12", Some("30"), "30", "0", "-18"),
        // Too much was invoiced.
        ("12", Some("12"), "15", "-3", "0"),
        ("20", Some("10"), "15", "0", "5"),
    ] {
        let expected = (number(to_invoice), number(accrual));
        assert_eq!(
            parts(earned, due, invoiced)?,
            expected,
            "{earned} {due:?} {invoiced}"
        );
    }
    Ok(())
}

#[test]
fn test_closing_ignores_a_tick_without_a_note() -> Result<()> {
    let silent = Decision {
        counts: ALL,
        note: "  ".to_owned(),
    };
    let accruals = [accrual(1, false, "50", "50", "0")];
    let open = closing(
        &accruals,
        &Proposals::default(),
        &[("draft|W-2", silent)],
        &[],
    )?;
    assert_eq!(totals(&open), (Decimal::ZERO, Decimal::ZERO));
    Ok(())
}

#[test]
fn test_closing_splits_an_estimate_by_kind() -> Result<()> {
    let proposals = Proposals {
        drafts: Vec::new(),
        estimates: vec![estimate("120", Some("0.25"))],
    };
    let ticked = [("estimate|Bolt|Shop AG", decision(ALL))];
    let open = closing(&[], &proposals, &ticked, &[])?;
    let found: Vec<_> = open
        .summary()
        .into_iter()
        .map(|line| (line.company, line.kind, line.parts.accrual.ifrs))
        .collect();
    // 9 of 12 months; the company is known from the conditions.
    let company = || "10".to_owned();
    assert_eq!(
        found,
        [
            (company(), OutputKind::PriceReduction, number("22.5")),
            (company(), OutputKind::Service, number("67.5")),
        ]
    );
    Ok(())
}

#[test]
fn test_closing_needs_a_split_for_an_estimate() -> Result<()> {
    let proposals = Proposals {
        drafts: Vec::new(),
        estimates: vec![estimate("120", None)],
    };
    let ticked = [("estimate|Bolt|Shop AG", decision(ALL))];
    let open = closing(&[], &proposals, &ticked, &[])?;
    assert_eq!(open.unknown(), 1, "nobody knows the kind");
    assert_eq!(totals(&open), (Decimal::ZERO, Decimal::ZERO));
    Ok(())
}

#[test]
fn test_closing_adds_adjustments() -> Result<()> {
    let adjustment = Adjustment {
        id: 1,
        company: "20".to_owned(),
        kind: OutputKind::Service,
        supplier: String::new(),
        amount: number("-5"),
        counts: IFRS,
        reason: "risk".to_owned(),
    };
    let open = closing(
        &[accrual(0, true, "12", "6", "2")],
        &Proposals::default(),
        &[],
        &[adjustment],
    )?;
    assert_eq!(totals(&open), (number("5"), number("4")));
    Ok(())
}

#[test]
fn test_closing_names_unknown_amounts() -> Result<()> {
    let unknown = Accrual {
        earned: Earned::default(),
        ..accrual(0, true, "0", "0", "2")
    };
    let open = closing(&[unknown], &Proposals::default(), &[], &[])?;
    assert_eq!(open.unknown(), 1);
    assert_eq!(totals(&open), (Decimal::ZERO, Decimal::ZERO));
    Ok(())
}

#[test]
fn test_closing_file_names_its_cut_off() -> Result<()> {
    let open = closing(&[], &Proposals::default(), &[], &[])?;
    let first = |last_posting| {
        let cut_off = CutOff {
            day: 20_726,
            last_posting,
        };
        let [summary, _] = open.sheets(&Accounts::default(), Some(cut_off));
        let texts = summary.rows.into_iter().next().unwrap_or_default();
        texts
            .into_iter()
            .skip(2)
            .map(|cell| match cell {
                OutputCell::Text(text) => text,
                _ => String::new(),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(first(20_726), ["Invoices posted up to", "30.09.2026"]);
    assert_eq!(
        first(20_725).last().map(String::as_str),
        Some("The SAP postings end on 29.09.2026")
    );
    Ok(())
}

#[test]
fn test_closing_sheets_agree() -> Result<()> {
    let accounts = Accounts {
        price_reduction: "81".to_owned(),
        service: "82".to_owned(),
    };
    let accruals = [
        accrual(0, true, "12", "6", "2"),
        Accrual {
            due: Some(number("45")),
            ..accrual(1, true, "50", "40", "0")
        },
    ];
    let open = closing(&accruals, &Proposals::default(), &[], &[])?;
    let [summary, details] = open.sheets(&accounts, None);
    assert_eq!(
        (summary.name.as_str(), details.name.as_str()),
        ("Summary", "Details")
    );
    let text = |text: &str| OutputCell::Text(text.to_owned());
    let amount = |amount: &str| OutputCell::Number(number(amount).round_dp(2));
    assert_eq!(
        summary.rows.get(3),
        Some(&vec![
            text("10"),
            text("82"),
            text("Service"),
            text("Acme"),
            amount("45"),
            amount("40"),
            amount("5"),
            amount("0"),
            amount("50"),
            amount("40"),
        ]),
        "{:?}",
        summary.rows
    );
    let last = summary.rows.last().context("no total")?;
    assert_eq!(last.get(8..), Some([amount("60"), amount("44")].as_slice()));
    assert_eq!(details.rows.len(), 3);
    for row in &details.rows {
        assert_eq!(row.len(), details.rows.first().map_or(0, Vec::len));
    }
    Ok(())
}

#[test]
fn test_closing_lists_missing_purchases_by_supplier() -> Result<()> {
    let since = |number, amount: &str| -> Result<Option<Missing>> {
        Ok(Some(Missing {
            since: crate::Quarter::new(2026, number).context("a quarter")?,
            amount: amount.parse()?,
            estimated: true,
        }))
    };
    let accruals = [
        Accrual {
            missing: since(3, "4")?,
            ..accrual(0, true, "12", "6", "2")
        },
        Accrual {
            missing: since(2, "1")?,
            ..accrual(1, true, "50", "40", "0")
        },
    ];
    let open = closing(&accruals, &Proposals::default(), &[], &[])?;
    let found = open.missing();
    let [only] = found.as_slice() else {
        anyhow::bail!("{found:?}");
    };
    assert_eq!((only.supplier.as_str(), only.conditions), ("Acme", 2));
    assert_eq!((only.since.number(), only.amount), (2, number("5")));
    assert!(only.estimated);
    let [_, details] = open.sheets(&Accounts::default(), None);
    let remark = details.rows.get(1).and_then(|row| row.get(11));
    let expected = "Purchases missing since Q3 2026, partly estimated";
    assert_eq!(remark, Some(&OutputCell::Text(expected.to_owned())));
    let ticks = [
        (no_purchases_key("Acme"), decision(IFRS)),
        (
            no_purchases_key("Bolt"),
            Decision {
                note: " ".to_owned(),
                ..decision(IFRS)
            },
        ),
        (no_purchases_key("Dune"), decision(Counts::default())),
        ("draft|W-2".to_owned(), decision(IFRS)),
    ]
    .into();
    assert_eq!(no_purchases(&ticks), ["Acme"].into());
    Ok(())
}

#[test]
fn test_closing_says_what_changed() -> Result<()> {
    let first = closing(
        &[
            accrual(0, true, "12", "6", "2"),
            accrual(1, true, "5", "5", "0"),
        ],
        &Proposals::default(),
        &[],
        &[],
    )?;
    let kept = first.kept();
    assert_eq!(first.changes(&kept), []);
    let second = closing(
        &[accrual(0, true, "14", "6", "2")],
        &Proposals::default(),
        &[],
        &[],
    )?;
    let found: Vec<_> = second
        .changes(&kept)
        .into_iter()
        .map(|change| (change.key, change.before, change.after))
        .collect();
    let nothing = Totals::default();
    let amounts = |ifrs: &str, hgb: &str| Totals {
        ifrs: number(ifrs),
        hgb: number(hgb),
    };
    assert_eq!(
        found,
        [
            ("W-1".to_owned(), amounts("10", "4"), amounts("12", "4")),
            ("W-2".to_owned(), amounts("5", "5"), nothing),
        ]
    );
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_closing_loses_no_cent(
        amounts in prop::collection::vec((0_usize..2, any::<i32>(), any::<i32>(), 0..=6_u32), 0..20),
        due in prop::option::of(any::<i32>()),
    ) {
        let accruals: Vec<_> = amounts
            .iter()
            .map(|&(condition, earned, invoiced, digits)| Accrual {
                condition,
                signed: true,
                earned: Earned {
                    ifrs: Some(Decimal::new(earned.into(), digits)),
                    hgb: Some(Decimal::new(earned.into(), digits)),
                },
                missing: None,
                due: due.map(|due| Decimal::new(due.into(), 3)),
                invoiced: Decimal::new(invoiced.into(), 2),
            })
            .collect();
        let open = closing(&accruals, &Proposals::default(), &[], &[])
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let kept: Decimal = open.kept().iter().map(|line| line.totals.ifrs).sum();
        prop_assert_eq!(totals(&open).0, kept);
        let [summary, details] = open.sheets(&Accounts::default(), None);
        let last = |sheet: &OutputSheet, column: usize| {
            sheet.rows.iter().skip(1).filter_map(|row| match row.get(column) {
                Some(OutputCell::Number(number)) => Some(*number),
                _ => None,
            }).collect::<Vec<_>>()
        };
        for (own, detail) in (4..10).zip(12..18) {
            let total = last(&summary, own).pop().unwrap_or_default();
            prop_assert_eq!(total, last(&details, detail).into_iter().sum::<Decimal>());
        }
        for line in &open.lines {
            let (parts, total) = (line.parts(), line.totals());
            prop_assert_eq!(parts.total(), total);
            // Neither part exceeds what is open.
            prop_assert!(parts.to_invoice.ifrs.abs() <= total.ifrs.abs());
            prop_assert!(parts.accrual.ifrs.abs() <= total.ifrs.abs());
        }
    }
}
