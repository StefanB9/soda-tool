use std::fs;

use anyhow::{Context, Result, bail};
use rust_decimal::Decimal;
use rust_xlsxwriter::Workbook as Writer;
use soda_core::{Hold, OutputKind, Quarter};
use soda_store::{Correction, SavedCorrection, Store};

use super::{
    corrections::{Billed, Reason},
    files::{open_book, prepare, write_all},
    past::load_past,
    *,
};
use crate::{
    book::test_support::{TempDir, fill},
    calculating::test_support::output_book,
    invoices::Invoices,
};

const DAY: u32 = 20_700;

fn q3() -> Result<Quarter> {
    Quarter::new(2026, 3).context("Q3")
}

fn list(conditions: &[[&str; 4]]) -> Result<OutputList> {
    let opened = open_book(output_book(conditions)?, q3()?)?;
    Ok(OutputList::new(
        opened,
        Vec::new(),
        Vec::new(),
        Recorded::default(),
        Vec::new(),
        Invoices::default(),
    ))
}

/// Older files: one of each kind, the second with W-2 for 6 EUR.
pub(crate) fn past_files(dir: &TempDir) -> Result<Vec<std::path::PathBuf>> {
    let price: [&[&str]; 2] = [
        &[
            "Scenario",
            "Sachkonto",
            "Condition ID SAP",
            "SAP No.",
            "SAP Name",
            "Company SAP",
            "Description (on JV)",
            "reached Level in %",
            "reached Level in currency",
            "BASE Q1 CLOSING",
            "DE Imports PV Share",
            "DE Imports PV value",
            "DE Imports Cond.Net",
            "Invoicing",
            "Currency",
            "Period Of Performance",
            "Comment SB",
        ],
        &[
            "1", "7", "W-9/26Q3", "", "", "", "", "", "", "", "100", "", "5",
        ],
    ];
    let service: [&[&str]; 2] = [
        &[
            "Sold-to",
            "Ship-to",
            "WKZ-ID",
            "Order Reason",
            "Order Currency",
            "WKZ-Basis",
            "WKZ%",
            "Amount",
            "Service Period Start",
            "Service Period End",
            "Comment X",
        ],
        &["77", "77", "W-2/26Q3", "R1", "EUR", "", "", "6"],
    ];
    let mut paths = Vec::new();
    for (name, rows) in [("price.xlsx", price), ("service.xlsx", service)] {
        let mut writer = Writer::new();
        fill(writer.add_worksheet().set_name("Final")?, 0, &rows)?;
        if name == "service.xlsx" {
            let about = writer.add_worksheet().set_name("description")?;
            fill(about, 0, &[&["XX", "10", "77", "W-2/26Q3", "Bonus"]])?;
        }
        paths.push(dir.file(name, &writer.save_to_buffer()?)?);
    }
    Ok(paths)
}

#[test]
fn test_list_ticks_only_what_was_never_invoiced() -> Result<()> {
    let list = list(&[
        ["W-1", "", "6", ""],
        ["W-2", "Service", "6", "5"],
        ["W-3", "Service", "6", "6"],
        ["W-4", "", "7", ""],
    ])?;
    let ids = |tab| -> Vec<_> {
        list.shown(tab, "")
            .into_iter()
            .filter_map(|index| Some(list.line(index)?.1.id.clone()))
            .collect()
    };
    assert_eq!(ids(OutputTab::Ready), ["W-1"]);
    assert_eq!(ids(OutputTab::Changed), ["W-2"]);
    assert_eq!(ids(OutputTab::Held), ["W-4"; 1], "Excel and the app differ");
    assert_eq!(
        ids(OutputTab::Done).len(),
        4 * 2 + 1,
        "Q1 and Q2 are invoiced"
    );
    let chosen: Vec<_> = list.chosen().iter().map(|item| item.condition).collect();
    assert_eq!(chosen, [0]);
    let held = list
        .shown(OutputTab::Held, "")
        .first()
        .copied()
        .context("nothing held")?;
    let (item, _) = list.line(held).context("no line")?;
    assert_eq!(item.state, Progress::Held(Hold::Unconfirmed));
    assert_eq!(list.shown(OutputTab::Ready, "acme").len(), 1);
    assert_eq!(list.shown(OutputTab::Ready, "w-2"), Vec::<usize>::new());
    Ok(())
}

#[test]
fn test_list_ticks_a_supplier_and_adds_up() -> Result<()> {
    let mut list = list(&[
        ["W-1", "", "6", ""],
        ["W-2", "Service", "6", "5"],
        ["W-3", "Service", "6", ""],
    ])?;
    let totals = |list: &OutputList| -> Vec<_> {
        list.totals()
            .into_iter()
            .map(|total| (total.kind, total.count, total.amount))
            .collect()
    };
    let six = Decimal::from(6);
    let both = [
        (OutputKind::PriceReduction, 1, six),
        (OutputKind::Service, 1, six),
    ];
    assert_eq!(totals(&list), both);
    let changed = list
        .shown(OutputTab::Changed, "")
        .first()
        .copied()
        .context("no change")?;
    list.tick(changed, true);
    assert_eq!(totals(&list), both, "a changed amount needs a reason");
    let correction = list
        .correction(changed, " wrong base ", DAY)
        .context("no correction")?;
    assert_eq!(
        (correction.before, correction.after),
        (Decimal::from(5), six)
    );
    assert_eq!(correction.reason, "wrong base");
    let saved = |correction| SavedCorrection {
        file: None,
        correction,
    };
    let outdated = Correction {
        after: 7.into(),
        ..correction.clone()
    };
    list.set_corrections(vec![saved(outdated)]);
    assert_eq!(totals(&list), both, "the amount changed again");
    assert_eq!(list.reason(changed), Reason::Before("wrong base"));
    list.set_corrections(vec![saved(correction)]);
    assert_eq!(list.reason(changed), Reason::Given("wrong base"));
    // A corrected service is billed again in full.
    assert_eq!(totals(&list)[1], (OutputKind::Service, 2, six + six));
    list.tick_supplier(changed, false);
    assert_eq!(totals(&list), []);
    list.tick_supplier(changed, true);
    assert_eq!(totals(&list)[1].1, 1, "changed amounts need their own tick");
    Ok(())
}

#[test]
fn test_files_are_written_remembered_and_offered_once() -> Result<()> {
    let dir = TempDir::new("outputs")?;
    let mut store = Store::in_memory()?;
    let past = load_past(&past_files(&dir)?, DAY)?;
    assert_eq!(past.codes.language, "XX");
    assert_eq!(past.codes.reasons.fixed, "", "no formula names it");
    past.save(&mut store)?;
    let mut codes = store.service_codes()?;
    codes.reasons.percent = "R0".to_owned();
    codes.reasons.fixed = "R1".to_owned();
    let bytes = output_book(&[
        ["W-1", "", "6", ""],
        ["W-2", "Service", "6", ""],
        ["W-3", "Service", "6", ""],
    ])?;
    let opened = open_book(bytes, q3()?)?;
    let mut list = OutputList::new(
        opened,
        Vec::new(),
        Vec::new(),
        Recorded::default(),
        Vec::new(),
        Invoices::default(),
    );
    assert_eq!(list.chosen().len(), 3);
    list.set_files(store.outputs()?);
    assert_eq!(list.chosen().len(), 2, "W-2 is in the older file");
    let layouts = store.layouts()?;
    let order = list.order(dir.path().join("book.xlsm"), layouts, codes, DAY);
    let prepared = prepare(&order)?;
    let written = write_all(&prepared, dir.path())?;
    let names: Vec<_> = written
        .files
        .iter()
        .map(|path| crate::files::file_name(path))
        .collect();
    assert_eq!(
        names,
        [
            "2026_PPR_2026_09_04.xlsx",
            "book - Q3 upload.xlsm",
            "2026_Service_2026_09_04.xlsx",
        ]
    );
    let again = write_all(&prepared, dir.path())?;
    assert_eq!(
        again
            .files
            .first()
            .map(|path| crate::files::file_name(path))
            .as_deref(),
        Some("2026_PPR_2026_09_04 (2).xlsx"),
        "never replaces a file"
    );
    let upload = soda_excel::Workbook::open(fs::read(written.files.get(1).context("no copy")?)?)?;
    let cells = upload.cells("SAP Upload ENTG")?;
    let rows: std::collections::BTreeSet<_> = cells.iter().map(|(at, _)| at.row()).collect();
    assert_eq!(
        rows.into_iter().collect::<Vec<_>>(),
        [1, 2, 3],
        "the old lines are gone"
    );
    store.save_outputs(&written.outputs)?;
    list.set_files(store.outputs()?);
    assert_eq!(list.chosen(), Vec::<&OutputItem>::new());
    let id = list
        .files()
        .iter()
        .find(|file| file.file.name.contains("PPR"))
        .context("not remembered")?
        .id;
    store.use_output(id, false)?;
    list.set_files(store.outputs()?);
    assert_eq!(list.chosen().len(), 1, "it never went to accounting");
    Ok(())
}

#[test]
fn test_prepare_says_what_is_missing() -> Result<()> {
    let list = list(&[["W-1", "", "6", ""], ["W-3", "Service", "6", ""]])?;
    let order = list.order("book.xlsm".into(), Vec::new(), ServiceCodes::default(), DAY);
    let error = match prepare(&order) {
        Ok(_) => bail!("it was prepared"),
        Err(error) => format!("{error:#}"),
    };
    assert!(error.contains("older price reduction file"), "{error}");
    Ok(())
}

#[test]
fn test_load_past_refuses_other_files() -> Result<()> {
    let dir = TempDir::new("outputs-other")?;
    let mut writer = Writer::new();
    fill(writer.add_worksheet(), 0, &[&["Total"]])?;
    let path = dir.file("other.xlsx", &writer.save_to_buffer()?)?;
    let error = load_past(&[path], DAY).err().context("it was read")?;
    assert!(format!("{error:#}").contains("other.xlsx"), "{error:#}");
    Ok(())
}

#[test]
fn test_an_older_file_keeps_the_newer_layout() -> Result<()> {
    let dir = TempDir::new("outputs-layout")?;
    let mut store = Store::in_memory()?;
    load_past(&past_files(&dir)?, DAY)?.save(&mut store)?;
    let before = store.layouts()?;
    let head = [
        "Sold-to",
        "Ship-to",
        "WKZ-ID",
        "Order Reason",
        "Order Currency",
        "WKZ-Basis",
        "WKZ%",
        "Amount",
        "Service Period Start",
        "Service Period End",
        "Comment",
    ];
    let line = ["77", "77", "W-2/26Q2", "R1", "EUR", "", "", "6"];
    let mut writer = Writer::new();
    fill(writer.add_worksheet().set_name("Old")?, 0, &[&head, &line])?;
    let path = dir.file("old.xlsx", &writer.save_to_buffer()?)?;
    load_past(&[path], DAY)?.save(&mut store)?;
    assert_eq!(store.outputs()?.len(), 3);
    assert_eq!(store.layouts()?, before);
    Ok(())
}

/// The listed corrections and how they are billed.
fn shown<'a>(list: &'a OutputList, search: &str) -> Vec<(String, Billed<'a>)> {
    let lines = list.corrections(None, search).into_iter();
    lines
        .map(|line| (line.correction.condition.clone(), line.billed))
        .collect()
}

#[test]
fn test_corrections_are_listed_once_a_file_bills_them() -> Result<()> {
    let dir = TempDir::new("outputs-corrections")?;
    let mut store = Store::in_memory()?;
    load_past(&past_files(&dir)?, DAY)?.save(&mut store)?;
    let mut codes = store.service_codes()?;
    codes.reasons.percent = "R0".to_owned();
    codes.reasons.fixed = "R1".to_owned();
    // The older file billed 6 for W-2, and SAP 5 for W-3.
    let mut list = list(&[["W-2", "Service", "4", ""], ["W-3", "Service", "0", "5"]])?;
    // Excel is right about both.
    list.doubted.clear();
    list.set_files(store.outputs()?);
    let first = |list: &OutputList, tab| list.shown(tab, "").first().copied();
    let changed = first(&list, OutputTab::Changed).context("nothing changed")?;
    let gone = first(&list, OutputTab::Held).context("nothing held")?;
    let noted = [
        list.correction(changed, "wrong base", DAY).context("W-2")?,
        list.correction(gone, "ended early", DAY).context("W-3")?,
    ];
    store.note_corrections(&noted)?;
    list.set_corrections(store.corrections()?);
    let by_hand = ("W-3".to_owned(), Billed::ByAccounting);
    assert_eq!(
        shown(&list, ""),
        std::slice::from_ref(&by_hand),
        "W-2 is in no file yet"
    );
    list.tick(changed, true);
    let order = list.order(dir.path().join("book.xlsm"), store.layouts()?, codes, DAY);
    let written = write_all(&prepare(&order)?, dir.path())?;
    store.save_outputs(&written.outputs)?;
    list.set_files(store.outputs()?);
    list.set_corrections(store.corrections()?);
    let output = written.outputs.first().context("no file")?;
    let name = &output.name;
    let billed = ("W-2".to_owned(), Billed::In(name));
    assert_eq!(shown(&list, ""), [billed.clone(), by_hand]);
    assert_eq!(shown(&list, "BASE"), [billed]);
    assert_eq!(list.corrected_quarters(), [q3()?]);
    let first = Quarter::new(2026, 1).context("Q1")?;
    assert_eq!(list.corrections(Some(first), "").len(), 0);
    let id = store.outputs()?.last().context("no file")?.id;
    store.use_output(id, false)?;
    list.set_files(store.outputs()?);
    assert_eq!(
        shown(&list, "w-2"),
        [("W-2".to_owned(), Billed::NotUsed(name))]
    );
    let changed = list.shown(OutputTab::Changed, "").first().copied();
    let changed = changed.context("it is open again")?;
    assert_eq!(list.reason(changed), Reason::Before("wrong base"));
    Ok(())
}
