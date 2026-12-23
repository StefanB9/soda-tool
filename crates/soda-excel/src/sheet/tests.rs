use std::fmt::Write;

use anyhow::Result;
use proptest::prelude::*;

use super::*;
use crate::error::ExcelError;

const HEAD: &str = r#"<?xml version="1.0"?><worksheet xmlns="main"><dimension ref="A1:AZ99"/>"#;
const TAIL: &str = r#"<mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells></worksheet>"#;

fn sheet(rows: &str) -> String {
    format!("{HEAD}<sheetData>{rows}</sheetData>{TAIL}")
}

fn number(text: &str) -> Result<CellValue> {
    Ok(CellValue::Number(text.parse()?))
}

fn text(text: &str) -> CellValue {
    CellValue::Text(text.to_owned())
}

fn edits<const N: usize>(edits: [(&str, CellValue); N]) -> Result<BTreeMap<CellRef, CellValue>> {
    let mut map = BTreeMap::new();
    for (cell, value) in edits {
        map.insert(cell.parse()?, value);
    }
    Ok(map)
}

fn check<const N: usize>(
    rows: &str,
    changes: [(&str, CellValue); N],
    expected: &str,
) -> Result<()> {
    assert_eq!(
        patch("Data", &sheet(rows), &edits(changes)?)?,
        sheet(expected)
    );
    Ok(())
}

fn refusal(rows: &str, cell: &str, value: CellValue) -> Result<Option<ExcelError>> {
    let result = patch("Data", &sheet(rows), &edits([(cell, value)])?);
    Ok(result
        .err()
        .and_then(|error| error.downcast_ref::<ExcelError>().cloned()))
}

#[test]
fn test_patch_without_edits_changes_nothing() -> Result<()> {
    let rows = "<row r=\"1\" spans=\"1:2\">\r\n<c r=\"A1\" t=\"s\"><v>0</v></c></row>";
    check(rows, [], rows)
}

#[test]
fn test_patch_replaces_a_value_and_keeps_the_style() -> Result<()> {
    check(
        r#"<row r="1"><c r="A1" s="5" t="s"><v>3</v></c><c r="B1"><v>2</v></c></row>"#,
        [("A1", number("-123.45")?)],
        r#"<row r="1"><c r="A1" s="5"><v>-123.45</v></c><c r="B1"><v>2</v></c></row>"#,
    )
}

#[test]
fn test_patch_fills_an_empty_formatted_cell() -> Result<()> {
    check(
        r#"<row r="1"><c r="A1" s="5"/></row>"#,
        [("A1", number("1")?)],
        r#"<row r="1"><c r="A1" s="5"><v>1</v></c></row>"#,
    )
}

#[test]
fn test_patch_writes_text_inline_and_escaped() -> Result<()> {
    check(
        r#"<row r="1"><c r="A1"><v>1</v></c></row>"#,
        [("A1", text(" a < b & c "))],
        r#"<row r="1"><c r="A1" t="inlineStr"><is><t xml:space="preserve"> a &lt; b &amp; c </t></is></c></row>"#,
    )
}

#[test]
fn test_patch_escapes_what_excel_would_decode() -> Result<()> {
    check(
        r#"<row r="1"><c r="A1"/></row>"#,
        [("A1", text("_x0041_ _x_ a\r\nb"))],
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t xml:space=\"preserve\">_x005F_x0041_ _x_ \
         a_x000D_\nb</t></is></c></row>",
    )
}

#[test]
fn test_patch_clears_a_cell_but_not_its_format() -> Result<()> {
    check(
        r#"<row r="1"><c r="A1" s="5"><v>3</v></c><c r="B1"><v>2</v></c></row>"#,
        [("A1", CellValue::Empty), ("B1", CellValue::Empty)],
        r#"<row r="1"><c r="A1" s="5"/></row>"#,
    )
}

#[test]
fn test_patch_clearing_a_missing_cell_changes_nothing() -> Result<()> {
    let rows = r#"<row r="1" spans="1:1"><c r="A1"><v>3</v></c></row><row r="2" ht="9"/>"#;
    check(
        rows,
        [
            ("C1", CellValue::Empty),
            ("A2", CellValue::Empty),
            ("A3", CellValue::Empty),
        ],
        &rows.replace(r#" spans="1:1""#, ""),
    )
}

#[test]
fn test_patch_inserts_cells_in_column_order() -> Result<()> {
    check(
        r#"<row r="1" spans="2:26"><c r="B1"><v>2</v></c><c r="Z1"><v>26</v></c></row>"#,
        [
            ("A1", number("1")?),
            ("C1", number("3")?),
            ("AA1", number("27")?),
        ],
        r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c><c r="C1"><v>3</v></c><c r="Z1"><v>26</v></c><c r="AA1"><v>27</v></c></row>"#,
    )
}

#[test]
fn test_patch_inserts_rows_in_order() -> Result<()> {
    check(
        r#"<row r="2"/><row r="4"><c r="A4"><v>4</v></c></row>"#,
        [
            ("A1", number("1")?),
            ("B2", number("2")?),
            ("A3", number("3")?),
            ("B3", number("3")?),
        ],
        r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="B2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="B3"><v>3</v></c></row><row r="4"><c r="A4"><v>4</v></c></row>"#,
    )
}

#[test]
fn test_patch_opens_an_empty_sheet_and_extends_the_dimension() -> Result<()> {
    let empty = r#"<worksheet><dimension ref="A1"/><sheetData/></worksheet>"#;
    assert_eq!(
        patch("Data", empty, &edits([("D7", number("1")?)])?)?,
        r#"<worksheet><dimension ref="A1:D7"/><sheetData><row r="7"><c r="D7"><v>1</v></c></row></sheetData></worksheet>"#
    );
    Ok(())
}

#[test]
fn test_patch_gives_new_cells_the_row_or_column_style() -> Result<()> {
    let head = r#"<worksheet><cols><col min="1" max="2" style="7"/><col min="3" max="3"/></cols>"#;
    let xml = format!(
        r#"{head}<sheetData><row r="1" s="9" customFormat="1"/><row r="2" s="9"/></sheetData></worksheet>"#
    );
    let changes = edits([
        ("A1", number("1")?),
        ("B2", number("2")?),
        ("C2", number("3")?),
        ("A3", number("4")?),
    ])?;
    assert_eq!(
        patch("Data", &xml, &changes)?,
        format!(
            r#"{head}<sheetData><row r="1" s="9" customFormat="1"><c r="A1" s="9"><v>1</v></c></row><row r="2" s="9"><c r="B2" s="7"><v>2</v></c><c r="C2"><v>3</v></c></row><row r="3"><c r="A3" s="7"><v>4</v></c></row></sheetData></worksheet>"#
        )
    );
    Ok(())
}

#[test]
fn test_patch_counts_rows_and_cells_without_a_reference() -> Result<()> {
    check(
        r"<row><c><v>1</v></c><c><v>2</v></c></row><row><c/><c><v>4</v></c></row>",
        [("B1", number("20")?), ("B2", number("40")?)],
        r#"<row><c><v>1</v></c><c r="B1"><v>20</v></c></row><row><c/><c r="B2"><v>40</v></c></row>"#,
    )
}

#[test]
fn test_patch_keeps_a_namespace_prefix() -> Result<()> {
    let xml = r#"<x:worksheet><x:sheetData><x:row r="1"/></x:sheetData></x:worksheet>"#;
    assert_eq!(
        patch("Data", xml, &edits([("A1", text("a"))])?)?,
        r#"<x:worksheet><x:sheetData><x:row r="1"><x:c r="A1" t="inlineStr"><x:is><x:t xml:space="preserve">a</x:t></x:is></x:c></x:row></x:sheetData></x:worksheet>"#
    );
    Ok(())
}

#[test]
fn test_patch_refuses_formula_cells() -> Result<()> {
    for formula in [
        "<f>1+1</f>",
        r#"<f t="shared" si="0"/>"#,
        r#"<f t="shared" ref="A1:A9" si="0">B1</f>"#,
    ] {
        let rows = format!(r#"<row r="1"><c r="A1">{formula}<v>2</v></c></row>"#);
        for value in [number("1")?, CellValue::Empty] {
            assert_eq!(
                refusal(&rows, "A1", value)?,
                Some(ExcelError::Formula {
                    sheet: "Data".to_owned(),
                    cell: "A1".parse()?,
                })
            );
        }
    }
    Ok(())
}

#[test]
fn test_patch_refuses_cells_filled_by_an_array_or_data_table() -> Result<()> {
    for kind in ["array", "dataTable"] {
        let rows = format!(
            r#"<row r="1"><c r="A1"><f t="{kind}" ref="A1:B2">X</f><v>1</v></c><c r="B1"><v>2</v></c></row>"#
        );
        for cell in ["B1", "A2"] {
            assert_eq!(
                refusal(&rows, cell, number("1")?)?,
                Some(ExcelError::Formula {
                    sheet: "Data".to_owned(),
                    cell: cell.parse()?,
                }),
                "{kind} {cell}"
            );
        }
        assert_eq!(refusal(&rows, "C1", number("1")?)?, None);
    }
    Ok(())
}

#[test]
fn test_patch_refuses_text_a_cell_cannot_hold() -> Result<()> {
    let rows = r#"<row r="1"><c r="A1"/></row>"#;
    for bad in [
        "a\u{1}b".to_owned(),
        "\u{ffff}".to_owned(),
        "x".repeat(32_768),
    ] {
        assert_eq!(
            refusal(rows, "A1", CellValue::Text(bad))?,
            Some(ExcelError::InvalidText {
                sheet: "Data".to_owned(),
                cell: "A1".parse()?,
            })
        );
    }
    assert_eq!(
        refusal(rows, "A1", CellValue::Text("x".repeat(32_767)))?,
        None
    );
    Ok(())
}

#[test]
fn test_patch_refuses_broken_sheets() -> Result<()> {
    for xml in [
        "<worksheet></worksheet>",
        "<worksheet><sheetData><row r=\"1\">",
        "<worksheet><sheetData></row></sheetData></worksheet>",
        r#"<worksheet><sheetData><row r="x"/></sheetData></worksheet>"#,
    ] {
        let error = patch("Data", xml, &edits([("A1", number("1")?)])?).err();
        assert!(
            matches!(
                error.as_ref().and_then(|error| error.downcast_ref()),
                Some(ExcelError::Damaged(_))
            ),
            "{xml}: {error:?}"
        );
    }
    Ok(())
}

/// What a generated cell holds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Missing,
    Formatted,
    Value,
    Formula,
}

fn cell_xml(cell: CellRef, kind: Kind) -> String {
    match kind {
        Kind::Missing => String::new(),
        Kind::Formatted => format!(r#"<c r="{cell}" s="2"/>"#),
        Kind::Value => format!(r#"<c r="{cell}" s="3" t="s"><v>8</v></c>"#),
        Kind::Formula => format!(r#"<c r="{cell}" s="4"><f>A1&amp;"x"</f><v>9</v></c>"#),
    }
}

const SIZE: u32 = 5;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// The patched sheet is the one that would have been generated with the
    /// edits in place: every other cell keeps its exact text.
    #[test]
    fn test_patch_changes_only_the_edited_cells(
        kinds in prop::collection::vec(
            prop::sample::select(vec![Kind::Missing, Kind::Formatted, Kind::Value, Kind::Formula]),
            25,
        ),
        changes in prop::collection::btree_map((1..=SIZE, 1..=SIZE), -1000_i64..1000, 0..8),
    ) {
        let mut before = String::new();
        let mut after = String::new();
        let mut applied = BTreeMap::new();
        let mut kinds = kinds.into_iter();
        for row in 1..=SIZE {
            let (mut old, mut new) = (String::new(), String::new());
            for column in 1..=SIZE {
                let cell = CellRef::new(row, column)?;
                let kind = kinds.next().unwrap_or(Kind::Missing);
                let text = cell_xml(cell, kind);
                old.push_str(&text);
                match changes.get(&(row, column)) {
                    Some(value) if kind != Kind::Formula => {
                        let style = match kind {
                            Kind::Formatted => r#" s="2""#,
                            Kind::Value => r#" s="3""#,
                            Kind::Missing | Kind::Formula => "",
                        };
                        write!(new, r#"<c r="{cell}"{style}><v>{value}</v></c>"#)?;
                        applied.insert(cell, CellValue::Number((*value).into()));
                    }
                    _ => new.push_str(&text),
                }
            }
            for (cells, rows) in [(&old, &mut before), (&new, &mut after)] {
                if !cells.is_empty() {
                    write!(rows, r#"<row r="{row}">{cells}</row>"#)?;
                }
            }
        }
        let head = "<worksheet><sheetData>";
        let tail = "</sheetData></worksheet>";
        let patched = patch("Data", &format!("{head}{before}{tail}"), &applied);
        prop_assert_eq!(
            patched.map_err(|error| TestCaseError::fail(error.to_string()))?,
            format!("{head}{after}{tail}")
        );
    }
}

fn formula(text: &str, replaces: Option<&str>) -> CellValue {
    CellValue::Formula {
        text: text.to_owned(),
        replaces: replaces.map(str::to_owned),
    }
}

#[test]
fn test_patch_writes_a_formula_without_a_result() -> Result<()> {
    check(
        r#"<row r="1"><c r="A1" s="5"/></row>"#,
        [
            ("A1", formula(r#"2*AVERAGE(Info!$T$4:$V$4)&"<""#, None)),
            ("B1", formula("A1", None)),
        ],
        r#"<row r="1"><c r="A1" s="5"><f>2*AVERAGE(Info!$T$4:$V$4)&amp;"&lt;"</f></c><c r="B1"><f>A1</f></c></row>"#,
    )
}

#[test]
fn test_patch_replaces_the_formula_it_was_given() -> Result<()> {
    check(
        r#"<row r="1"><c r="A1" s="5"><f>1*A2&amp;"x"</f><v>9</v></c></row>"#,
        [("A1", formula("2*A2", Some(r#"1*A2&"x""#)))],
        r#"<row r="1"><c r="A1" s="5"><f>2*A2</f></c></row>"#,
    )
}

#[test]
fn test_patch_refuses_to_replace_any_other_formula() -> Result<()> {
    let held = Some(ExcelError::Formula {
        sheet: "Data".to_owned(),
        cell: "A1".parse()?,
    });
    let own = r#"<row r="1"><c r="A1"><f>1*A2</f></c></row>"#;
    assert_eq!(refusal(own, "A1", formula("2*A2", None))?, held);
    assert_eq!(refusal(own, "A1", formula("2*A2", Some("1*A3")))?, held);
    for attributes in [r#"t="shared" ref="A1:A9" si="0""#, r#"t="array" ref="A1""#] {
        let row = format!(r#"<row r="1"><c r="A1"><f {attributes}>1*A2</f></c></row>"#);
        assert_eq!(
            refusal(&row, "A1", formula("2*A2", Some("1*A2")))?,
            held,
            "{attributes}"
        );
    }
    Ok(())
}

#[test]
fn test_patch_refuses_when_the_formula_to_replace_is_gone() -> Result<()> {
    let gone = Some(ExcelError::NoFormula {
        sheet: "Data".to_owned(),
        cell: "A1".parse()?,
    });
    for row in ["", r#"<row r="1"><c r="A1"><v>1</v></c></row>"#] {
        assert_eq!(
            refusal(row, "A1", formula("2*A2", Some("1*A2")))?,
            gone,
            "{row}"
        );
    }
    Ok(())
}

#[test]
fn test_patch_refuses_a_malformed_formula() -> Result<()> {
    for text in ["", "=A1", "a\u{1}", &"1".repeat(8193)] {
        assert_eq!(
            refusal("", "A1", formula(text, None))?,
            Some(ExcelError::InvalidFormula {
                sheet: "Data".to_owned(),
                cell: "A1".parse()?,
            })
        );
    }
    Ok(())
}
