//! Changes a synthetic workbook and reads it back with another library.

use std::io::{Cursor, Read, Write};

use anyhow::{Context, Result};
use calamine::{Data, Reader, Xlsx};
use rust_xlsxwriter::{Format, Workbook as Writer};
use soda_excel::{CellValue, Change, ExcelError, PartDifference, Workbook, differing_parts};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

/// Two sheets of figures and a formula, plus a binary part that stands in for
/// macros and pivot data.
fn workbook() -> Result<Vec<u8>> {
    let mut writer = Writer::new();
    let money = Format::new().set_num_format("#,##0.00");
    let sheet = writer.add_worksheet().set_name("Manual")?;
    sheet.write_string(0, 0, "Supplier")?;
    sheet.write_string(1, 0, "Example Ltd")?;
    sheet.write_number_with_format(1, 1, 100.5, &money)?;
    sheet.write_formula(1, 2, "=B2*2")?;
    writer
        .add_worksheet()
        .set_name("Other")?
        .write_number(0, 0, 7)?;
    let bytes = writer.save_to_buffer()?;
    let mut package = ZipWriter::new_append(Cursor::new(bytes))?;
    package.start_file("xl/extra.bin", SimpleFileOptions::default())?;
    package.write_all(&[0, 159, 146, 150, 255])?;
    Ok(package.finish()?.into_inner())
}

fn change(sheet: &str, cell: &str, value: CellValue) -> Result<Change> {
    Ok(Change {
        sheet: sheet.to_owned(),
        cell: cell.parse()?,
        value,
    })
}

#[test]
fn test_changed_workbook_reads_back_and_keeps_every_other_part() -> Result<()> {
    let before = workbook()?;
    let after = Workbook::open(before.clone())?.with_changes(&[
        change("Manual", "B2", CellValue::Number("123.45".parse()?))?,
        change("Manual", "A4", CellValue::Text("Näw & <Co>".to_owned()))?,
        change("Manual", "A1", CellValue::Empty)?,
    ])?;

    assert_eq!(
        differing_parts(&before, &after)?,
        [PartDifference::Changed(
            "xl/worksheets/sheet1.xml".to_owned()
        )],
        "the synthetic workbook already recalculates on opening"
    );
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(&after))?;
    let manual = book.worksheet_range("Manual")?;
    let value = |row, column| manual.get_value((row, column)).cloned();
    assert_eq!(value(1, 1), Some(Data::Float(123.45)));
    assert_eq!(value(3, 0), Some(Data::String("Näw & <Co>".to_owned())));
    assert_eq!(value(1, 0), Some(Data::String("Example Ltd".to_owned())));
    assert!(matches!(value(0, 0), None | Some(Data::Empty)));
    let formulas = book.worksheet_formula("Manual")?;
    assert_eq!(formulas.get_value((1, 2)).map(String::as_str), Some("B2*2"));
    Ok(())
}

#[test]
fn test_unchanged_parts_keep_their_compressed_bytes() -> Result<()> {
    let before = workbook()?;
    let after = Workbook::open(before.clone())?.with_changes(&[change(
        "Manual",
        "B2",
        CellValue::Number(1.into()),
    )?])?;
    let raw = |bytes: &[u8]| -> Result<Vec<u8>> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))?;
        let index = archive
            .index_for_name("xl/worksheets/sheet2.xml")
            .context("no second sheet")?;
        let mut data = Vec::new();
        archive.by_index_raw(index)?.read_to_end(&mut data)?;
        Ok(data)
    };
    assert_eq!(raw(&before)?, raw(&after)?);
    Ok(())
}

#[test]
fn test_one_refused_change_refuses_all() -> Result<()> {
    let error = Workbook::open(workbook()?)?
        .with_changes(&[
            change("Other", "A1", CellValue::Number(1.into()))?,
            change("Manual", "C2", CellValue::Number(1.into()))?,
        ])
        .err()
        .context("the formula was replaced")?;
    assert_eq!(
        error.downcast_ref(),
        Some(&ExcelError::Formula {
            sheet: "Manual".to_owned(),
            cell: "C2".parse()?,
        })
    );
    Ok(())
}
