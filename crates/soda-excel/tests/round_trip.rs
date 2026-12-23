//! Changes a synthetic workbook and reads it back with another library.

use std::io::{Cursor, Read, Write};

use anyhow::{Context, Result};
use calamine::{Data, Reader, Xlsx};
use rust_xlsxwriter::{Format, Workbook as Writer};
use soda_excel::{
    CellValue, Change, ExcelError, PartDifference, StoredFormula, StoredValue, Workbook,
    differing_parts,
};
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

#[test]
fn test_cells_reads_what_another_library_wrote() -> Result<()> {
    let book = Workbook::open(workbook()?)?;
    let cells = book.cells("Manual")?;
    let cell = |at: &str| -> Result<_> { Ok(cells.get(at.parse()?).cloned().unwrap_or_default()) };
    assert_eq!(
        cell("A2")?.value,
        Some(StoredValue::Text("Example Ltd".to_owned()))
    );
    assert_eq!(
        cell("B2")?.value,
        Some(StoredValue::Number("100.5".parse()?))
    );
    assert_eq!(
        cell("C2")?.formula,
        Some(StoredFormula::Own("B2*2".to_owned()))
    );
    assert_eq!(book.cells("Other")?.iter().count(), 1);
    assert!(book.cells("Missing").is_err());
    Ok(())
}

#[test]
fn test_replaced_formula_reads_back() -> Result<()> {
    let formula = |text: &str, replaces: Option<&str>| CellValue::Formula {
        text: text.to_owned(),
        replaces: replaces.map(str::to_owned),
    };
    let after = Workbook::open(workbook()?)?.with_changes(&[
        change("Manual", "C2", formula("B2*3", Some("B2*2")))?,
        change("Manual", "D2", formula("AVERAGE(Other!$A$1:$C$1)", None))?,
    ])?;
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(&after))?;
    let formulas = book.worksheet_formula("Manual")?;
    let at = |column| formulas.get_value((1, column)).map(String::as_str);
    assert_eq!(at(2), Some("B2*3"));
    assert_eq!(at(3), Some("AVERAGE(Other!$A$1:$C$1)"));
    Ok(())
}
