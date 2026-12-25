use anyhow::{Context, Result};
use soda_core::{ByHand, MatchKey, PriceBasis};

use super::*;
use crate::book::{Book, test_support::workbook};

const QUERY: &str = "manufacturer,supplier,quarter,sales,list,net1
ACME,ACME,2026-04-01,100,110,90
ACME,ACME,2026-07-01,150,160,140
BOLT,BOLT,2026-04-01,40,44,36
BOLT,BOLT,2026-07-01,44,48,40
CORK,CORK,2026-04-01,7,8,6
CORK,CORK,2026-07-01,9,10,8
DUNE,DUNE,2026-07-01,1,1,1
";

const SALES: &str = "Autoship - Sales Price";

/// Acme and Bolt fit their second quarter, Bolt's USD row is empty, Cork is
/// split, Dune has no figures and Elm is not in the query.
fn session(saved: &BTreeMap<RowKey, Decision>) -> Result<Session> {
    let book = Book::open(workbook(&[
        ["1", "Acme", SALES, "", "100", "", "", "EUR"],
        ["2", "Bolt", SALES, "", "40", "43", "", "EUR"],
        [
            "2",
            "Bolt",
            "USD - Autoship Sales Price",
            "",
            "",
            "",
            "",
            "USD",
        ],
        ["3", "Cork", SALES, "", "=7*(A1)", "", "", "EUR"],
        ["4", "Dune", SALES, "", "", "", "", "EUR"],
        ["5", "Elm", SALES, "", "0", "", "", "EUR"],
    ])?)?;
    Ok(Session::new(
        book.rows().to_vec(),
        book.rates().clone(),
        QueryResult::parse(QUERY)?,
        saved,
        Quarter::new(2026, 3).context("Q3")?,
    ))
}

fn states(session: &Session) -> Vec<State> {
    session.lines().iter().map(|line| line.state).collect()
}

fn acme() -> Decision {
    Decision::Use(Rule {
        key: MatchKey::Manufacturer("ACME".to_owned()),
        basis: PriceBasis::Sales,
    })
}

#[test]
fn test_session_starts_with_suggestions_only() -> Result<()> {
    let session = session(&BTreeMap::new())?;
    assert_eq!(
        states(&session),
        [
            State::Unconfirmed,
            State::Unconfirmed,
            State::Unconfirmed,
            State::Unconfirmed,
            State::Unconfirmed,
            State::NoRule
        ]
    );
    assert_eq!(session.figures(), [], "nothing is written unconfirmed");
    let suggested = |index: usize| session.lines().get(index).and_then(|l| l.decision.clone());
    assert_eq!(suggested(0), Some(acme()));
    assert_eq!(
        suggested(2),
        Some(Decision::Skip),
        "the other Bolt row takes the sales already"
    );
    assert_eq!(session.supported(), 3);
    Ok(())
}

#[test]
fn test_session_confirms_what_the_figures_support() -> Result<()> {
    let mut session = session(&BTreeMap::new())?;
    let saved = session.confirm_supported();
    let ids: Vec<_> = saved
        .iter()
        .map(|(key, _)| key.supplier_id.as_str())
        .collect();
    assert_eq!(ids, ["1", "2", "3"]);
    assert_eq!(
        states(&session),
        [
            State::Ready,
            State::Differs,
            State::Unconfirmed,
            State::ByHand(ByHand::Split),
            State::Unconfirmed,
            State::NoRule
        ]
    );
    assert_eq!(session.supported(), 0);
    assert_eq!(session.figures(), [(7, NewFigure::Number(150.into()))]);
    let first = session.lines().first().context("no line")?;
    assert_eq!(first.change, Some(50.into()));
    assert!(first.is_large_change());
    assert_eq!(session.shown(Tab::ToDo, ""), [2, 3, 4, 5]);
    assert_eq!(session.shown(Tab::Ready, ""), [0]);
    assert_eq!(session.shown(Tab::All, "bOLT"), [1, 2]);
    assert_eq!(session.shown(Tab::Differs, "acme"), Vec::<usize>::new());
    Ok(())
}

#[test]
fn test_rule_text_starts_with_the_name() {
    let both = Decision::Use(Rule {
        key: MatchKey::Both {
            manufacturer: "ACME".to_owned(),
            supplier: "BOLT".to_owned(),
        },
        basis: PriceBasis::Net1,
    });
    assert_eq!(rule_text(&acme()), "ACME · manufacturer · Sales");
    assert_eq!(rule_text(&both), "ACME from BOLT · Net 1");
    assert_eq!(rule_text(&Decision::Skip), "Don't fill");
}

#[test]
fn test_session_writes_only_what_is_ticked() -> Result<()> {
    let mut session = session(&BTreeMap::new())?;
    session.tick(0, true);
    assert_eq!(session.figures(), [], "not confirmed yet");
    session.confirm_supported();
    session.tick(1, true);
    session.tick(3, true);
    assert_eq!(
        session.figures(),
        [
            (7, NewFigure::Number(150.into())),
            (8, NewFigure::Number(44.into()))
        ],
        "a figure to enter by hand is not written"
    );
    session.tick(0, false);
    assert_eq!(session.figures().len(), 1);
    Ok(())
}

#[test]
fn test_session_leaves_sales_counted_twice_unticked() -> Result<()> {
    let mut session = session(&BTreeMap::new())?;
    session.confirm_supported();
    let key = session.decide(4, acme()).context("no row")?;
    assert_eq!(key.supplier_id, "4");
    assert_eq!(states_at(&session, 0), Some(State::Twice));
    assert_eq!(states_at(&session, 4), Some(State::Twice));
    assert_eq!(session.figures(), []);
    session.tick(0, true);
    assert_eq!(session.figures().len(), 1, "the user may insist");
    session.decide(4, Decision::Skip);
    assert_eq!(states_at(&session, 0), Some(State::Ready));
    assert_eq!(states_at(&session, 4), Some(State::Skipped));
    assert_eq!(session.decide(99, Decision::Skip), None);
    Ok(())
}

fn states_at(session: &Session, index: usize) -> Option<State> {
    session.lines().get(index).map(|line| line.state)
}

#[test]
fn test_session_uses_saved_decisions_and_names_missing_rates() -> Result<()> {
    let key = RowKey {
        supplier_id: "2".to_owned(),
        description: "USD - Autoship Sales Price".to_owned(),
    };
    let rule = Decision::Use(Rule {
        key: MatchKey::Supplier("bolt".to_owned()),
        basis: PriceBasis::List,
    });
    let session = session(&BTreeMap::from([(key, rule)]))?;
    assert_eq!(states_at(&session, 2), Some(State::Ready));
    assert!(matches!(
        session.figures().as_slice(),
        [(9, NewFigure::Formula { text, .. })] if text.starts_with("48*AVERAGE(")
    ));
    assert_eq!(session.missing_rates(), [9]);
    Ok(())
}

#[test]
fn test_session_changes_the_quarter() -> Result<()> {
    let mut session = session(&BTreeMap::new())?;
    session.confirm_supported();
    session.tick(0, false);
    let second = Quarter::new(2026, 2).context("Q2")?;
    session.set_quarter(second);
    assert_eq!(session.quarter(), second);
    assert_eq!(states_at(&session, 0), Some(State::Same));
    session.set_quarter(Quarter::new(2026, 3).context("Q3")?);
    assert_eq!(session.figures().len(), 1, "ticks start afresh");
    Ok(())
}
