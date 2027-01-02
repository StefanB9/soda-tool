//! Writes the file with the new conditions.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, ensure};
use soda_core::{CellChange, EntryBook, EntryCell, EntryDraft, SignedDraft, date, entry_file};
use soda_excel::{NewCell, NewSheet, StoredValue, Workbook, new_workbook, save_new};

use crate::outputs::files::free_name;

/// The first day of Excel's calendar, before 1970-01-01.
const EXCEL_TO_1970: u32 = 25_569;

/// A file to be written.
#[derive(Debug, Clone)]
pub(crate) struct EntryOrder {
    pub(crate) book: EntryBook,
    /// The new conditions with their positions in the database.
    pub(crate) entries: Vec<(i64, EntryDraft)>,
    pub(crate) changes: Vec<CellChange>,
    pub(crate) signed: Vec<SignedDraft>,
    /// The rows to delete, because a new contract does not have them.
    pub(crate) dropped: BTreeSet<String>,
    /// Today, counted from 1970-01-01.
    pub(crate) day: u32,
    /// The conditions with postings of the workbook's year, if that is known.
    pub(crate) invoiced: Option<BTreeSet<String>>,
}

pub(crate) fn new_cell(cell: &EntryCell) -> NewCell {
    match cell {
        EntryCell::Empty => NewCell::Empty,
        EntryCell::Number(number) => NewCell::Number(*number),
        EntryCell::Share(share) => NewCell::Share(*share),
        EntryCell::Text(text) => NewCell::Text(text.clone()),
        EntryCell::Link { text, url } => NewCell::Link {
            text: text.clone(),
            url: url.clone(),
        },
        EntryCell::Day(day) => NewCell::Day(*day),
    }
}

/// True if a file has a cell as it was meant.
fn is_same(cell: &EntryCell, found: Option<&StoredValue>) -> bool {
    match (cell, found) {
        (EntryCell::Empty, None) => true,
        (
            EntryCell::Number(number) | EntryCell::Share(number),
            Some(StoredValue::Number(found)),
        ) => number.round_dp(12) == found.round_dp(12),
        (EntryCell::Text(text) | EntryCell::Link { text, .. }, Some(StoredValue::Text(found))) => {
            text == found
        }
        (EntryCell::Day(day), Some(StoredValue::Number(found))) => {
            *found == (day + EXCEL_TO_1970).into()
        }
        _ => false,
    }
}

/// The file's content, read again to be sure.
pub(crate) fn entry_bytes(order: &EntryOrder) -> Result<Vec<u8>> {
    let drafts: Vec<EntryDraft> = order
        .entries
        .iter()
        .map(|(_, draft)| draft.clone())
        .collect();
    let file = entry_file(
        &order.book,
        &drafts,
        &order.changes,
        &order.signed,
        &order.dropped,
        order.day,
        order.invoiced.as_ref(),
    );
    let file = file.map_err(|(index, problems)| {
        let problem = problems.first().map(ToString::to_string);
        anyhow!("new row {}: {}", index + 1, problem.unwrap_or_default())
    })?;
    let sheets = [
        ("New rows", &file.rows),
        ("Manual entries", &file.figures),
        ("Changes", &file.changes),
    ];
    let cells = sheets.map(|(name, rows)| {
        let rows = rows.iter().map(|row| row.iter().map(new_cell).collect());
        (name, rows.collect::<Vec<Vec<_>>>())
    });
    let new: Vec<NewSheet<'_>> = cells
        .iter()
        .map(|(name, rows)| NewSheet {
            name,
            head: 1,
            rows,
        })
        .collect();
    let bytes = new_workbook(&new)?;
    let written = Workbook::open(bytes.clone()).context("the new file cannot be read again")?;
    for (name, rows) in sheets {
        let found = written.cells(name)?;
        for (row, cells) in (1..).zip(rows) {
            for (column, cell) in (1..).zip(cells) {
                let at = soda_excel::CellRef::new(row, column)?;
                let value = found.get(at).and_then(|cell| cell.value.as_ref());
                ensure!(
                    is_same(cell, value),
                    "the new file does not hold what it should in {at} of \"{name}\"; nothing was \
                     written"
                );
            }
        }
    }
    Ok(bytes)
}

/// Writes the file for a year's workbook into a folder; a name that is taken
/// gets a number.
pub(crate) fn write_entries(book: u16, day: u32, bytes: &[u8], folder: &Path) -> Result<PathBuf> {
    let (year, month, day) = date(day).context("today is not known")?;
    let stem = format!("New_conditions_{book}_{year:04}-{month:02}-{day:02}");
    let path = free_name(folder, &stem, "xlsx");
    save_new(&path, bytes)?;
    Ok(path)
}

/// Builds a workbook for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use anyhow::Result;
    use rust_xlsxwriter::{Formula, Workbook as Writer};

    use crate::book::test_support::{fill, saved_by_excel};

    const HEAD: [&str; 41] = [
        "Link to CCH",
        "Condition ID",
        "Supplier (manual)",
        "Pur. Org.",
        "Contractor",
        "SAP No.",
        "Currency (manual)",
        "Description (on JV)",
        "PoP from",
        "PoP until",
        "Validity",
        "Invoicing",
        "Considered as…",
        "JV SIGNED",
        "(valid) contract year in SODA",
        "agreed / draft",
        "status of agreement (categorisation)",
        "Condition to be not considered",
        "Comment consideration",
        "Match Manual Entries",
        "Identifier (for match only)",
        "Levels in € / %",
        "Interpolation",
        "Incremental bonus",
        "Growth level 1",
        "Growth level 2",
        "Discount in € / %",
        "Discount level 1",
        "Discount level 2",
        "Condition date (one-off)",
        "Marker PV Share from Manual Entries",
        "To be invoiced Q1 (curr.)",
        "To be invoiced Q2 (curr.)",
        "To be invoiced Q3 (curr.)",
        "To be invoiced Q4 (curr.)",
        "Base 2026",
        "Comment",
        // Some columns have no header.
        "",
        "value",
        "estimation",
        "Leading Purchaser",
    ];

    /// A workbook with Acme's quarterly services: number, description and
    /// share.
    pub(crate) fn entry_workbook(rows: &[[&str; 3]]) -> Result<Vec<u8>> {
        draft_workbook(rows, &[])
    }

    /// The same as `book`, but for 2025.
    pub(crate) fn of_last_year(book: &[u8]) -> Result<Vec<u8>> {
        use soda_excel::{CellRef, CellValue, Change, Workbook};

        let own = Workbook::open(book.to_vec())?;
        let headers = [
            ("Combined - Details", 3, "Base 2026", "Base 2025"),
            ("Manual Entries", 1, "PV 2025", "PV 2024"),
        ];
        let mut changes = Vec::new();
        for (sheet, row, old, new) in headers {
            let cells = own.cells(sheet)?;
            for column in 1..=60 {
                let cell = CellRef::new(row, column)?;
                let value = cells.get(cell).and_then(|own| own.value.as_ref());
                if value == Some(&soda_excel::StoredValue::Text(old.to_owned())) {
                    changes.push(Change {
                        sheet: sheet.to_owned(),
                        cell,
                        value: CellValue::Text(new.to_owned()),
                    });
                }
            }
        }
        own.with_changes(&changes)
    }

    /// The same with drafts below them.
    pub(crate) fn draft_workbook(rows: &[[&str; 3]], drafts: &[[&str; 3]]) -> Result<Vec<u8>> {
        let mut rows = lines(rows);
        rows.append(&mut draft_lines(drafts));
        workbook_of(&rows)
    }

    fn draft_lines<'a>(drafts: &[[&'a str; 3]]) -> Vec<Vec<&'a str>> {
        let mut drafts = lines(drafts);
        for draft in &mut drafts {
            for (cell, text) in draft.iter_mut().skip(13).zip([
                "no",
                "2026",
                "draft",
                "probable",
                "46000",
                "Not Signed Yet",
            ]) {
                *cell = text;
            }
        }
        drafts
    }

    /// The same with the status of each signed row.
    pub(crate) fn status_workbook(rows: &[[&str; 4]], drafts: &[[&str; 3]]) -> Result<Vec<u8>> {
        let own: Vec<[&str; 3]> = rows.iter().map(|[a, b, c, _]| [*a, *b, *c]).collect();
        let mut own = lines(&own);
        for (line, [.., status]) in own.iter_mut().zip(rows) {
            if let Some(cell) = line.get_mut(16) {
                *cell = status;
            }
        }
        own.append(&mut draft_lines(drafts));
        workbook_of(&own)
    }

    /// A workbook with rows of Bolt and suppliers without rows: name, SAP
    /// number, contractor and organisation.
    pub(crate) fn supplier_workbook(suppliers: &[[&str; 4]]) -> Result<Vec<u8>> {
        let mut rows = lines(&[["WKZ-9001", "Marketing", "0.09"]]);
        for supplier in rows.iter_mut().filter_map(|row| row.get_mut(2)) {
            *supplier = "Bolt";
        }
        let mut writer = writer_of(&rows)?;
        let head: [&str; 4] = ["Supplier (manual)", "SAP No.", "Contractor", "Pur. Org."];
        let mut lines: Vec<&[&str]> = vec![&head];
        lines.extend(suppliers.iter().map(<[_; 4]>::as_slice));
        fill(
            writer.add_worksheet().set_name("Quarter Estimation")?,
            3,
            &lines,
        )?;
        saved_by_excel(writer.save_to_buffer()?)
    }

    /// A workbook with rows of tickets: ticket, number, description and
    /// whether it is signed.
    pub(crate) fn ticket_workbook(rows: &[[&str; 4]]) -> Result<Vec<u8>> {
        let mut own = Vec::with_capacity(rows.len());
        for [ticket, id, description, signed] in rows {
            let mut line = lines(&[[*id, *description, "0.02"]]);
            for line in &mut line {
                let new = [(0, *ticket), (13, *signed)];
                for (column, text) in new {
                    if let Some(cell) = line.get_mut(column) {
                        *cell = text;
                    }
                }
                if *signed == "no"
                    && let Some(cell) = line.get_mut(15)
                {
                    *cell = "draft";
                }
                line.resize(HEAD.len(), "");
                for (cell, text) in line.iter_mut().skip(HEAD.len() - 2).zip(["10.5", "EM"]) {
                    *cell = text;
                }
            }
            own.append(&mut line);
        }
        workbook_of(&own)
    }

    fn lines<'a>(rows: &[[&'a str; 3]]) -> Vec<Vec<&'a str>> {
        rows.iter()
            .map(|[id, description, share]| {
                vec![
                    "",
                    id,
                    "Acme",
                    "shop",
                    "Shop AG",
                    "77",
                    "EUR",
                    description,
                    "46023",
                    "46387",
                    "permanent",
                    "quarterly",
                    "Service",
                    "yes",
                    "2026",
                    "agreed",
                    "certain",
                    "",
                    "",
                    "Supplier Report",
                    "Total",
                    "in €",
                    "no",
                    "no",
                    "0",
                    "",
                    "in %",
                    share,
                ]
            })
            .collect()
    }

    fn workbook_of(rows: &[Vec<&str>]) -> Result<Vec<u8>> {
        saved_by_excel(writer_of(rows)?.save_to_buffer()?)
    }

    fn writer_of(rows: &[Vec<&str>]) -> Result<Writer> {
        let mut lines: Vec<&[&str]> = vec![&[], &[], &HEAD];
        lines.extend(rows.iter().map(Vec::as_slice));
        lines.push(&["", "_TEMP", "XXXX"]);
        let mut writer = Writer::new();
        let conditions = writer.add_worksheet().set_name("Combined - Details")?;
        fill(conditions, 0, &lines)?;
        for (row, line) in (0..).zip(&lines).skip(3) {
            if let Some(key) = line.first().filter(|key| !key.is_empty()) {
                let link = format!("HYPERLINK(\"https://tickets.example/\"&\"{key}\",\"{key}\")");
                conditions.write_formula(row, 0, Formula::new(link).set_result(*key))?;
            }
        }
        let figures: [&[&str]; 2] = [
            &[
                "Contractor",
                "Supplier",
                "Description",
                "Type of manual entry",
                "SAP Number",
                "Q1",
                "Q2",
                "Q3",
                "Q4",
                "t/o share",
                "currency",
                "PV 2025",
                "SAP or Supplier",
                "Month Update",
            ],
            &[
                "Shop AG",
                "Acme",
                "Total",
                "Supplier Report",
                "77",
                "1",
                "1",
                "1",
                "1",
                "1",
                "EUR",
                "5",
                "Supplier",
                "45658",
            ],
        ];
        fill(
            writer.add_worksheet().set_name("Manual Entries")?,
            0,
            &figures,
        )?;
        Ok(writer)
    }
}
