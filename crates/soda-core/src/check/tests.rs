use anyhow::{Context, Result};
use proptest::prelude::*;

mod unusual;

use super::*;
use crate::layout::{Content, Value, test_support::Cells};

/// The conditions sheet's headers; "Note" is one no rule knows.
const HEAD: [&str; 33] = [
    "Condition ID",
    "Supplier (manual)",
    "Marker Supplier (manual)",
    "Description (on JV)",
    "Considered as…",
    "status of agreement (categorisation)",
    "Condition to be not considered",
    "Match Manual Entries",
    "Identifier (for match only)",
    "x-rate",
    "Base 2025",
    "Base 2026",
    "reached Level in %",
    "value considered (€)",
    "Status Check",
    "Check Marker PV Share",
    "Supplier Country",
    "Nettowert Q1",
    "Nettowert Q2",
    "Nettowert Q3",
    "Nettowert Q4",
    "Δ Invoiced (curr.) Total ",
    "Check Service",
    "PV Value",
    "reporting Quarter",
    "Note",
    "Discount in € / %",
    "Growth level 1",
    "Discount level 1",
    "Growth level 2",
    "Discount level 2",
    "Growth level 3",
    "Discount level 3",
];

/// A condition of the supplier Acme without anything wrong.
const GOOD: [&str; 33] = [
    "W-1",
    "Acme",
    "Acme-X",
    "Bonus",
    "Reduction",
    "certain",
    "",
    "Manual",
    "Total",
    "1",
    "90",
    "100",
    "0.02",
    "2",
    "ok",
    "",
    "DE",
    "",
    "",
    "",
    "",
    "",
    "-",
    "",
    "",
    "",
    "in %",
    "0",
    "0.02",
    "",
    "",
    "",
    "",
];

/// `GOOD` with some columns changed.
fn line(changes: &[(&str, &'static str)]) -> Result<Vec<&'static str>> {
    let mut line = GOOD.to_vec();
    for (header, value) in changes {
        let at = HEAD.iter().position(|head| head.trim() == *header);
        *at.and_then(|at| line.get_mut(at))
            .context("no such column")? = value;
    }
    Ok(line)
}

struct Fixture {
    conditions: Vec<Vec<&'static str>>,
    figures: Vec<[&'static str; 7]>,
    base: Vec<&'static str>,
    estimates: Vec<&'static str>,
    info: &'static str,
    split: Option<Quarter>,
    errors: Vec<ErrorCell>,
}

impl Fixture {
    fn new(conditions: Vec<Vec<&'static str>>) -> Self {
        Self {
            conditions,
            figures: vec![["Acme", "Total", "25", "25", "50", "", "EUR"]],
            base: vec!["Acme-X"],
            estimates: vec!["Acme-X"],
            // 2026-07-31
            info: "46234",
            split: Quarter::new(2026, 3),
            errors: Vec::new(),
        }
    }

    fn check(&self) -> Result<Check> {
        let mut top = vec![""; HEAD.len()];
        *top.get_mut(24).context("reporting quarter")? = "reporting Quarter";
        *top.get_mut(25).context("its value")? = "Q3";
        let mut second = vec![""; HEAD.len()];
        *second.get_mut(23).context("broken check")? = "#REF!";
        let mut rows = vec![top.as_slice(), second.as_slice(), HEAD.as_slice()];
        rows.extend(self.conditions.iter().map(Vec::as_slice));
        let conditions = Cells::new(1, &rows);
        let mut errors = self.errors.clone();
        for ((row, column), content) in &conditions.0 {
            if let Content {
                value: Value::Error(code),
                ..
            } = content
            {
                errors.push(error(CONDITIONS, *row, *column, code));
            }
        }
        let head = [
            "Supplier",
            "Description",
            "Q1",
            "Q2",
            "Q3",
            "Q4",
            "currency",
        ];
        let mut figures = vec![head.as_slice()];
        figures.extend(self.figures.iter().map(<[_; 7]>::as_slice));
        let keys = |names: &[&'static str]| {
            let rows: Vec<[&str; 1]> = names.iter().map(|name| [*name]).collect();
            let mut lines: Vec<&[&str]> = vec![&["Match Supplier & Contractor"]];
            lines.extend(rows.iter().map(<[_; 1]>::as_slice));
            Cells::new(4, &lines)
        };
        let found = check(&CheckSheets {
            conditions: &conditions,
            figures: &Cells::new(6, &figures),
            base: &keys(&self.base),
            estimates: &keys(&self.estimates),
            info: &Cells::new(10, &[&["Reporting Month", self.info]]),
            split: self.split,
            errors: &errors,
        })?;
        Ok(found)
    }

    /// The only finding besides the check that is always broken.
    fn only(&self) -> Result<Finding> {
        let mut findings = self.check()?.findings;
        findings.retain(|finding| finding.cause != Cause::BrokenChecks);
        let first = findings.pop().context("nothing found")?;
        anyhow::ensure!(findings.is_empty(), "more found: {findings:?}");
        Ok(first)
    }
}

fn error(sheet: &str, row: u32, column: u32, code: &str) -> ErrorCell {
    ErrorCell {
        sheet: sheet.to_owned(),
        row,
        column,
        code: code.to_owned(),
    }
}

fn members(finding: &Finding) -> Vec<&str> {
    finding.members.iter().map(String::as_str).collect()
}

#[test]
fn test_check_finds_nothing_in_a_good_workbook() -> Result<()> {
    let found = Fixture::new(vec![GOOD.to_vec()]).check()?;
    assert_eq!(found.quarter, Quarter::new(2026, 3));
    let causes: Vec<_> = found.findings.iter().map(|f| f.cause.clone()).collect();
    assert_eq!(causes, [Cause::BrokenChecks], "a check with a lost column");
    let broken = found.findings.first().context("no finding")?;
    assert_eq!(broken.group(), Group::Harmless);
    assert_eq!(members(broken), ["PV Value"]);
    Ok(())
}

#[test]
fn test_check_names_the_supplier_that_has_the_figures() -> Result<()> {
    let lost = line(&[
        ("Condition ID", "W-2"),
        ("Identifier (for match only)", "Autoship - Acme"),
        ("Base 2026", "0"),
        ("value considered (€)", "0"),
        ("x-rate", "2"),
    ])?;
    let mut fixture = Fixture::new(vec![GOOD.to_vec(), lost]);
    let nowhere = fixture.only()?;
    assert_eq!(
        nowhere.cause,
        Cause::NoRow {
            supplier: "Acme".to_owned(),
            identifier: "Autoship - Acme".to_owned(),
            elsewhere: None,
        }
    );
    assert_eq!((nowhere.effect, nowhere.group()), (None, Group::Affects));
    fixture
        .figures
        .push(["Bolt", "autoship - acme", "100", "200", "", "", "EUR"]);
    let found = fixture.only()?;
    assert_eq!(found.key(), nowhere.key(), "a hint does not change it");
    assert_eq!(members(&found), ["W-2"]);
    assert_eq!(
        found.effect,
        Some(3.into()),
        "2% of 300, at a rate of 2 to the euro"
    );
    let Cause::NoRow { elsewhere, .. } = found.cause else {
        anyhow::bail!("another cause");
    };
    assert_eq!(
        elsewhere,
        Some(Elsewhere {
            row: 8,
            supplier: "Bolt".to_owned()
        })
    );
    Ok(())
}

#[test]
fn test_check_suggests_only_a_row_nobody_uses() -> Result<()> {
    let lost = line(&[
        ("Condition ID", "W-2"),
        ("Identifier (for match only)", "Rest"),
        ("Base 2026", "0"),
        ("value considered (€)", "0"),
    ])?;
    let bolt = line(&[
        ("Condition ID", "W-3"),
        ("Supplier (manual)", "Bolt"),
        ("Identifier (for match only)", "Rest"),
    ])?;
    let mut fixture = Fixture::new(vec![GOOD.to_vec(), lost, bolt]);
    fixture
        .figures
        .push(["Bolt", "Rest", "100", "200", "", "", "EUR"]);
    assert!(matches!(
        fixture.only()?.cause,
        Cause::NoRow {
            elsewhere: None,
            ..
        }
    ));
    Ok(())
}

#[test]
fn test_check_ignores_conditions_that_do_not_count() -> Result<()> {
    let changes = [
        ("status of agreement (categorisation)", "old"),
        ("status of agreement (categorisation)", "improbable"),
        ("Condition to be not considered", "46000"),
        ("Condition ID", "_TEMP"),
        // A fixed amount needs no figures.
        ("value considered (€)", "500"),
    ];
    for change in changes {
        let mut all = vec![
            ("Identifier (for match only)", "Nothing"),
            ("Base 2026", "0"),
            ("value considered (€)", "0"),
        ];
        all.push(change);
        let causes = Fixture::new(vec![line(&all)?]).check()?.findings;
        assert_eq!(causes.len(), 1, "{change:?}: {causes:?}");
    }
    Ok(())
}

#[test]
fn test_check_lists_bases_of_zero_together() -> Result<()> {
    let zero = |id, source, supplier| {
        line(&[
            ("Condition ID", id),
            ("Match Manual Entries", source),
            ("Supplier (manual)", supplier),
            ("Base 2026", "0"),
            ("value considered (€)", "0"),
        ])
    };
    let mut found = Fixture::new(vec![
        zero("W-1", "Manual", "acme")?,
        zero("W-2", "", "Bolt")?,
    ]);
    found.figures = vec![["Acme", "Total", "0", "", "", "", "EUR"]];
    let found = found.only()?;
    assert_eq!(found.cause, Cause::NoBase);
    assert_eq!(members(&found), ["W-1", "W-2"]);
    let place = found.places.first().context("no place")?;
    assert_eq!(
        (place.sheet.as_str(), place.cell.as_str()),
        (CONDITIONS, "L4")
    );
    assert_eq!(place.about, "acme, W-1: Bonus");
    assert_eq!(place.shows, "0, nothing entered for Q2, Q3");
    let last = found.places.last().context("no place")?;
    assert_eq!(last.shows, "0");
    Ok(())
}

#[test]
fn test_finding_is_accepted_for_each_condition() -> Result<()> {
    let lost = |id| {
        line(&[
            ("Condition ID", id),
            ("Identifier (for match only)", "Rest"),
            ("Base 2026", "0"),
            ("value considered (€)", "0"),
        ])
    };
    let mut fixture = Fixture::new(vec![GOOD.to_vec(), lost("W-2")?, lost("W-3")?]);
    fixture
        .figures
        .push(["Bolt", "Rest", "100", "200", "", "", "EUR"]);
    let found = fixture.only()?;
    assert!(found.is_by_condition());
    let one = found.member_acceptance("W-3");
    assert_eq!(one.key, "no row|acme|rest|condition|W-3");
    assert_eq!(one.members, ["W-3".to_owned()].into());
    assert_eq!(
        (one.effect, found.effect),
        (Some(6.into()), Some(12.into()))
    );
    let broken = fixture.check()?.findings.into_iter().next_back();
    assert!(!broken.context("no finding")?.is_by_condition());
    Ok(())
}

#[test]
fn test_check_takes_a_figure_of_zero_as_checked() -> Result<()> {
    let zero = line(&[("Base 2026", "0"), ("value considered (€)", "0")])?;
    let mut fixture = Fixture::new(vec![zero]);
    // The fourth quarter is not over yet.
    fixture.figures = vec![["Acme", "Total", "0", "0", "0", "", "EUR"]];
    let causes = fixture.check()?.findings;
    assert_eq!(causes.len(), 1, "{causes:?}");
    // Every row of the condition has to be checked.
    fixture
        .figures
        .push(["Acme", "Total", "0", "", "0", "", "EUR"]);
    let found = fixture.only()?;
    assert_eq!(found.cause, Cause::NoBase);
    let place = found.places.first().context("no place")?;
    assert_eq!(place.shows, "0, nothing entered for Q2");
    Ok(())
}

#[test]
fn test_check_explains_errors_in_conditions() -> Result<()> {
    let reason = |fixture: &Fixture| -> Result<_> {
        match fixture.only()?.cause {
            Cause::Error { reason, .. } => Ok(reason),
            other => anyhow::bail!("another cause: {other:?}"),
        }
    };
    let broken = |source| line(&[("Match Manual Entries", source), ("Base 2026", "#N/A")]);
    let mut fixture = Fixture::new(vec![broken("")?]);
    assert_eq!(reason(&fixture)?, ErrorReason::Unknown);
    fixture.estimates.clear();
    assert_eq!(reason(&fixture)?, ErrorReason::NotInEstimates);
    fixture.base = vec!["Bolt-X"];
    assert_eq!(reason(&fixture)?, ErrorReason::NotInBase);
    fixture.conditions = vec![broken("Manual")?];
    assert_eq!(reason(&fixture)?, ErrorReason::Unknown, "it has a row");
    fixture.figures = vec![["Acme", "Total", "1", "#DIV/0!", "", "", "EUR"]];
    fixture.errors = vec![error("Figures", 7, 4, "#DIV/0!")];
    let all = fixture.check()?.findings;
    assert!(
        all.iter().any(|finding| matches!(
            finding.cause,
            Cause::Error {
                reason: ErrorReason::Figures(7),
                ..
            }
        )),
        "{all:?}"
    );
    let country = Fixture::new(vec![line(&[("Supplier Country", "#N/A")])?]);
    assert_eq!(reason(&country)?, ErrorReason::NoCountry);
    Ok(())
}

#[test]
fn test_check_shows_an_error_in_any_unknown_column() -> Result<()> {
    let fixture = Fixture::new(vec![line(&[("Note", "#REF!")])?]);
    let found = fixture.only()?;
    assert_eq!(found.group(), Group::Affects);
    let place = found.places.first().context("no place")?;
    assert_eq!(
        (place.cell.as_str(), place.shows.as_str()),
        ("Z4", "Note: #REF!")
    );
    let check = Fixture::new(vec![line(&[("PV Value", "#N/A")])?]).check()?;
    assert_eq!(check.findings.len(), 1, "only the check itself is broken");
    Ok(())
}

#[test]
fn test_check_ignores_rounding_in_services() -> Result<()> {
    let service = |net, country| {
        line(&[
            ("Considered as…", "Service"),
            ("Nettowert Q1", net),
            ("Nettowert Q2", "10"),
            ("Δ Invoiced (curr.) Total", "30"),
            ("Check Service", "check"),
            ("Supplier Country", country),
            ("x-rate", "2"),
        ])
    };
    let rounding = Fixture::new(vec![service("20.01", "DE")?]).check()?;
    assert_eq!(rounding.findings.len(), 1, "one cent is rounding");
    let found = Fixture::new(vec![service("10", "DE")?]).only()?;
    assert_eq!(found.effect, Some(5.into()), "in euros");
    let found = Fixture::new(vec![service("", "#N/A")?]).only()?;
    assert_eq!(
        found.cause,
        Cause::Service {
            supplier: "Acme".to_owned(),
            no_country: true
        }
    );
    Ok(())
}

#[test]
fn test_check_repeats_the_workbooks_own_checks() -> Result<()> {
    let status = [("Status Check", "CHECK")];
    let old = [
        ("Status Check", "CHECK"),
        ("Condition ID", "W-2"),
        ("Supplier (manual)", "Bolt"),
        ("status of agreement (categorisation)", "old"),
    ];
    let found = Fixture::new(vec![line(&status)?, line(&old)?]).only()?;
    assert_eq!(found.cause, Cause::Status);
    assert_eq!(members(&found), ["W-1", "W-2"]);
    let shows: Vec<_> = found.places.iter().map(|p| p.shows.as_str()).collect();
    assert_eq!(shows, ["certain", "old, not considered"]);
    let marker = Fixture::new(vec![line(&[("Check Marker PV Share", "check")])?]).only()?;
    assert_eq!(marker.cause, Cause::Marker);
    Ok(())
}

#[test]
fn test_check_compares_the_quarters_of_the_sheets() -> Result<()> {
    let mut fixture = Fixture::new(vec![GOOD.to_vec()]);
    // 2026-03-31
    fixture.info = "46112";
    let found = fixture.only()?;
    assert_eq!(found.cause, Cause::Period);
    let shows: Vec<_> = found.places.iter().map(|p| p.shows.as_str()).collect();
    assert_eq!(shows, ["Q3", "Q1 2026", "Q3 2026"]);
    fixture.info = "";
    fixture.split = None;
    assert_eq!(fixture.check()?.findings.len(), 1, "unknown is not wrong");
    Ok(())
}

#[test]
fn test_check_puts_other_errors_together_by_sheet() -> Result<()> {
    let mut fixture = Fixture::new(vec![GOOD.to_vec()]);
    fixture.errors = vec![
        error("Pivot", 5, 2, "#DIV/0!"),
        error("Pivot", 6, 2, "#DIV/0!"),
        error("Pivot", 6, 3, "#N/A"),
    ];
    let found = fixture.only()?;
    assert_eq!(found.group(), Group::Harmless);
    assert_eq!(members(&found), ["B", "C"]);
    let places: Vec<_> = found
        .places
        .iter()
        .map(|place| (place.cell.as_str(), place.shows.as_str()))
        .collect();
    assert_eq!(places, [("B5", "2 × #DIV/0!"), ("C6", "1 × #N/A")]);
    Ok(())
}

#[test]
fn test_check_keeps_the_key_figures() -> Result<()> {
    let old = line(&[
        ("status of agreement (categorisation)", "old"),
        ("Base 2026", "#N/A"),
    ])?;
    let mut fixture = Fixture::new(vec![GOOD.to_vec(), old]);
    fixture
        .figures
        .push(["Acme", "Total", "7", "", "", "", "EUR"]);
    let snapshot = fixture.check()?.snapshot;
    assert_eq!(snapshot.quarter, Quarter::new(2026, 3));
    let conditions: Vec<_> = snapshot
        .conditions
        .iter()
        .map(|(id, figures)| (id.as_str(), figures.status.as_str(), figures.base))
        .collect();
    assert_eq!(
        conditions,
        [
            ("W-1", "certain", Some(100.into())),
            ("W-1 (2)", "old, not considered", None)
        ]
    );
    let figures: Vec<_> = snapshot
        .figures
        .iter()
        .map(|(name, figures)| (name.description.as_str(), figures[0]))
        .collect();
    assert_eq!(
        figures,
        [("Total", Some(25.into())), ("Total (2)", Some(7.into()))]
    );
    Ok(())
}

#[test]
fn test_check_names_a_missing_column() -> Result<()> {
    let empty = Cells::default();
    let sheets = CheckSheets {
        conditions: &empty,
        figures: &empty,
        base: &empty,
        estimates: &empty,
        info: &empty,
        split: None,
        errors: &[],
    };
    let error = check(&sheets).err().context("accepted")?;
    assert_eq!(
        error,
        CoreError::MissingHeader("row with the column \"Condition ID\"")
    );
    Ok(())
}

fn finding(members: &[u8], effect: Option<i64>) -> Finding {
    Finding {
        cause: Cause::NoBase,
        members: members.iter().map(ToString::to_string).collect(),
        places: Vec::new(),
        effect: effect.map(Decimal::from),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_acceptance_ends_when_a_finding_gets_worse(
        old in proptest::collection::vec(0_u8..9, 1..6),
        new in proptest::collection::vec(0_u8..9, 1..6),
        effects in proptest::option::of((0_i64..5, 0_i64..5)),
    ) {
        let accepted = finding(&old, effects.map(|(old, _)| old)).acceptance();
        let found = finding(&new, effects.map(|(_, new)| new));
        let worse = new.iter().any(|member| !old.contains(member))
            || effects.is_some_and(|(old, new)| new > old);
        prop_assert_eq!(found.is_covered_by(&accepted), !worse);
        let mut other = found;
        other.cause = Cause::Period;
        prop_assert!(!other.is_covered_by(&accepted), "another finding");
    }
}
