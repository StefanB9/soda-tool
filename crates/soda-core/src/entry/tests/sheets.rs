use std::collections::BTreeSet;

use anyhow::{Context, Result};
use rust_decimal::Decimal;

use super::{HEAD, ROWS, book, conditions, contract, draft, figures, share, term};
use crate::{
    calculate::{Level, Unit},
    contract::{Aspect, Offer},
    entry::{
        EntryCell, EntryDraft, EntryField, EntryFile, PlannedChange, entry_file, read_entry_book,
    },
    layout::{Formula, Value},
};

const DAY: u32 = 20_800;

fn at(row: &[EntryCell], header: &str) -> Result<EntryCell> {
    let column = HEAD.iter().position(|head| *head == header);
    let cell = column.and_then(|column| row.get(column));
    cell.cloned().with_context(|| format!("no {header}"))
}

fn text(text: &str) -> EntryCell {
    EntryCell::Text(text.to_owned())
}

fn number(value: i64, scale: u32) -> EntryCell {
    EntryCell::Number(Decimal::new(value, scale).normalize())
}

fn percent(value: i64, scale: u32) -> EntryCell {
    EntryCell::Share(Decimal::new(value, scale).normalize())
}

fn file(drafts: &[EntryDraft]) -> Result<EntryFile> {
    let file = entry_file(&book()?, drafts, &[], &[], &BTreeSet::new(), DAY, None);
    file.map_err(|(index, problems)| anyhow::anyhow!("{index}: {problems:?}"))
}

/// The texts of a sheet's lines after its header.
fn lines(rows: &[Vec<EntryCell>]) -> Vec<String> {
    let line = |row: &Vec<EntryCell>| {
        let cells: Vec<String> = row.iter().map(ToString::to_string).collect();
        cells.join("|")
    };
    rows.iter().skip(1).map(line).collect()
}

#[test]
fn test_file_has_the_typed_columns_only() -> Result<()> {
    let mut draft = draft()?;
    draft.set(EntryField::Ticket, "CCH-1");
    let file = file(&[draft])?;
    let [head, row] = file.rows.as_slice() else {
        anyhow::bail!("not one row");
    };
    assert_eq!(head.len(), HEAD.len());
    assert_eq!(row.len(), HEAD.len());
    for (header, cell) in [
        ("Link to CCH", text("CCH-1")),
        ("Condition ID", text("WKZ-9054")),
        ("Supplier (manual)", text("Acme")),
        ("SAP No.", number(77, 0)),
        ("PoP from", EntryCell::Day(20_454)),
        ("PoP until", EntryCell::Day(20_818)),
        ("Validity", text("permanent")),
        ("Considered as…", text("Service")),
        ("JV SIGNED", text("yes")),
        ("(valid) contract year in SODA", number(2026, 0)),
        ("agreed / draft", text("agreed")),
        ("status of agreement (categorisation)", text("certain")),
        ("Condition to be not considered", EntryCell::Empty),
        ("Levels in € / %", text("in €")),
        ("Growth level 1", number(0, 0)),
        ("Discount in € / %", text("in %")),
        ("Discount level 1", percent(3, 2)),
        ("Discount level 2", EntryCell::Empty),
        ("Condition date (one-off)", EntryCell::Empty),
        // Formulas of the template row.
        ("Marker", EntryCell::Empty),
        ("value", EntryCell::Empty),
    ] {
        assert_eq!(at(row, header)?, cell, "{header}");
    }
    assert!(file.figures.len() == 1, "the line exists");
    let steps = lines(&file.changes);
    assert_eq!(steps.len(), 1);
    let step = steps.first().context("no step")?;
    // Acme's last row is 8; the template is in row 10.
    assert!(
        step.contains("row 10") && step.contains("below row 8"),
        "{step}"
    );
    Ok(())
}

#[test]
fn test_file_links_the_ticket_where_the_workbook_does() -> Result<()> {
    let mut cells = conditions(&ROWS);
    let link = cells.0.entry((4, 1)).or_default();
    link.formula = Some(Formula::Own(
        r#"HYPERLINK("https://a.example/"&"ABC-1","ABC-1")"#.to_owned(),
    ));
    link.value = Value::Text("ABC-1".to_owned());
    let book = read_entry_book(&cells, &figures())?;
    let mut draft = draft()?;
    draft.set(EntryField::Ticket, "ABC-2");
    let planned = PlannedChange {
        id: "WKZ-9050".to_owned(),
        header: "Link to CCH".to_owned(),
        new: text("ABC-3"),
    };
    let change = book.resolve(&planned).context("no such cell")?;
    let file = entry_file(&book, &[draft], &[change], &[], &BTreeSet::new(), DAY, None);
    let file = file.map_err(|(index, problems)| anyhow::anyhow!("{index}: {problems:?}"))?;
    let link = |key: &str| EntryCell::Link {
        text: key.to_owned(),
        url: format!("https://a.example/{key}"),
    };
    let row = file.rows.get(1).context("no row")?;
    assert_eq!(at(row, "Link to CCH")?, link("ABC-2"));
    assert_eq!(at(row, "Condition ID")?, text("WKZ-9054"), "no ticket");
    let step = file.changes.get(1).context("no step")?;
    assert_eq!(step.get(7), Some(&link("ABC-3")));
    // "Values" would turn the link into a text.
    let paste = file.changes.get(2).and_then(|step| step.first());
    let paste = paste.context("no step")?.to_string();
    assert!(paste.contains("Paste Special with Formulas"), "{paste}");
    Ok(())
}

#[test]
fn test_file_writes_levels_drafts_and_one_offs() -> Result<()> {
    let mut one = draft()?;
    for (field, text) in [
        (EntryField::Number, "Temp-0009"),
        (EntryField::Signed, "no"),
        (EntryField::Grants, "from 10%: 1%, from 20%: 2.5%"),
        (EntryField::Interpolated, "yes"),
        (EntryField::Invoicing, "one-off"),
        (EntryField::Due, "30.09.2026"),
    ] {
        one.set(field, text);
    }
    let mut two = draft()?;
    two.set(EntryField::Grants, "80,000");
    let file = file(&[one, two])?;
    let row = file.rows.get(1).context("no row")?;
    for (header, cell) in [
        ("JV SIGNED", text("no")),
        ("agreed / draft", text("draft")),
        ("status of agreement (categorisation)", text("probable")),
        ("Condition to be not considered", EntryCell::Day(DAY)),
        ("Comment consideration", text("Not Signed Yet")),
        ("Levels in € / %", text("in %")),
        ("Interpolation", text("yes")),
        ("Growth level 1", percent(1, 1)),
        ("Growth level 2", percent(2, 1)),
        ("Discount level 2", percent(25, 3)),
        ("Condition date (one-off)", EntryCell::Day(20_726)),
    ] {
        assert_eq!(at(row, header)?, cell, "{header}");
    }
    let row = file.rows.get(2).context("no second row")?;
    assert_eq!(at(row, "Discount in € / %")?, text("in €"));
    assert_eq!(at(row, "Discount level 1")?, number(80_000, 0));
    Ok(())
}

#[test]
fn test_file_adds_a_missing_line_of_figures_once() -> Result<()> {
    let mut first = draft()?;
    first.set(EntryField::Identifier, "Wet");
    let mut second = first.clone();
    second.set(EntryField::Number, "WKZ-9055");
    let file = file(&[first, second])?;
    let own = lines(&file.figures);
    assert_eq!(
        own,
        ["|Shop AG||Acme|Wet|Supplier Report|77|||||1|EUR||Supplier|45658"]
    );
    let steps = lines(&file.changes);
    assert!(
        steps.iter().any(|step| step.contains("PV 2025")),
        "{steps:?}"
    );
    assert_eq!(steps.len(), 3, "the rows, the line and last year's volume");
    Ok(())
}

#[test]
fn test_file_cancels_the_replaced_row() -> Result<()> {
    let mut draft = draft()?;
    draft.set(EntryField::Replaces, "WKZ-9050");
    let file = file(&[draft])?;
    let steps = lines(&file.changes);
    let cells: Vec<&str> = steps.iter().take(3).map(String::as_str).collect();
    assert!(
        cells
            .iter()
            .all(|step| step.contains("|5|") && step.contains("WKZ-9050")),
        "{cells:?}"
    );
    assert!(
        cells.iter().any(|step| step.contains("certain|old")),
        "{cells:?}"
    );
    assert!(
        cells.iter().any(|step| step.contains("Cancel, Old")),
        "{cells:?}"
    );
    Ok(())
}

#[test]
fn test_changes_name_only_cells_that_differ() -> Result<()> {
    let book = book()?;
    let levels = Offer::Levels {
        discount_in: Unit::Percent,
        levels_in: Unit::Percent,
        levels: vec![Level {
            from: Decimal::new(1, 1),
            discount: Decimal::new(3, 2),
        }],
    };
    let mut own = term("Marketing Rabatt", None, levels);
    own.interpolated = true;
    let aspects = [Aspect::Levels, Aspect::Interpolation, Aspect::Kind];
    let changes = book.changes(5, &contract(), &own, &aspects, None);
    let changes: Vec<_> = changes
        .iter()
        .map(|change| {
            (
                change.header.as_str(),
                change.old.to_string(),
                change.new.to_string(),
            )
        })
        .collect();
    let expected = [
        ("Levels in € / %", "in €", "in %"),
        ("Growth level 1", "0%", "10%"),
        ("Discount level 1", "2%", "3%"),
        ("Interpolation", "no", "yes"),
    ];
    let expected = expected.map(|(header, old, new)| (header, old.to_owned(), new.to_owned()));
    assert_eq!(changes, expected);
    Ok(())
}

#[test]
fn test_changes_clear_levels_that_are_gone() -> Result<()> {
    let mut cells = conditions(&ROWS);
    for (header, value) in [("Growth level 2", 5), ("Discount level 2", 9)] {
        let column = HEAD.iter().position(|head| *head == header);
        let column = u32::try_from(column.context("no column")?)? + 1;
        let own = cells.0.entry((5, column)).or_default();
        own.value = Value::Number(Decimal::new(value, 2));
    }
    let book = read_entry_book(&cells, &figures())?;
    let own = term("Marketing Rabatt", None, share(2));
    let changes = book.changes(5, &contract(), &own, &[Aspect::Levels], None);
    let changes: Vec<_> = changes
        .iter()
        .map(|change| (change.header.as_str(), change.new.clone()))
        .collect();
    let expected = [
        ("Growth level 2", EntryCell::Empty),
        ("Discount level 2", EntryCell::Empty),
    ];
    assert_eq!(changes, expected);
    // Without a difference and without the row there is nothing to change.
    let same = super::book()?;
    assert_eq!(
        same.changes(5, &contract(), &own, &[Aspect::Discount], None),
        []
    );
    assert_eq!(
        same.changes(99, &contract(), &own, &[Aspect::Discount], None),
        []
    );
    Ok(())
}

#[test]
fn test_file_refuses_a_draft_with_problems() -> Result<()> {
    let mut bad = draft()?;
    bad.clear(EntryField::Kind);
    let refused = entry_file(
        &book()?,
        &[draft()?, bad],
        &[],
        &[],
        &BTreeSet::new(),
        DAY,
        None,
    );
    assert_eq!(refused.err().map(|(index, _)| index), Some(1));
    Ok(())
}

#[test]
fn test_file_names_the_rows_as_they_are_after_each_step() -> Result<()> {
    let mut other = draft()?;
    other.set(EntryField::Number, "WKZ-9056");
    other.set(EntryField::Supplier, "Bolt");
    let mut second = draft()?;
    second.set(EntryField::Number, "WKZ-9055");
    let file = file(&[draft()?, other, second])?;
    let steps = lines(&file.changes);
    // Bolt is below Acme, so it comes first and moves the template down.
    let expected = [
        ["1 copy of row 10 below row 9", "line 2 of"],
        ["2 copies of row 11 below row 8", "lines 3 to 4 of"],
    ];
    for (step, parts) in steps.iter().zip(expected) {
        assert!(parts.iter().all(|part| step.contains(part)), "{step}");
    }
    let numbers: Vec<_> = file
        .rows
        .iter()
        .map(|row| at(row, "Condition ID"))
        .collect();
    let numbers: Vec<_> = numbers.into_iter().skip(1).collect::<Result<_>>()?;
    assert_eq!(numbers, ["WKZ-9056", "WKZ-9054", "WKZ-9055"].map(text));
    Ok(())
}

#[test]
fn test_planned_changes_follow_the_workbook() -> Result<()> {
    let book = book()?;
    let plan = |header: &str, new: &str| {
        let plan = PlannedChange {
            id: "WKZ-9050".to_owned(),
            header: header.to_owned(),
            new: text(new),
        };
        book.resolve(&plan)
    };
    let change = plan("Invoicing", "annually").context("no change")?;
    assert_eq!((change.row, change.column), (5, 13));
    assert_eq!(
        (change.old.clone(), change.new.clone()),
        (text("quarterly"), text("annually"))
    );
    assert_eq!(PlannedChange::from(&change).header, "Invoicing");
    let done = plan("Invoicing", "quarterly").context("no change")?;
    assert_eq!(done.old, done.new, "it is done");
    assert_eq!(plan("other", "x"), None);
    Ok(())
}
