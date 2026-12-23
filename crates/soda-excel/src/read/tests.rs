use proptest::prelude::*;

use super::*;
use crate::cell::{StoredFormula, StoredValue};

fn read(rows: &str, strings: &[&str]) -> Result<Cells> {
    let strings: Vec<String> = strings.iter().map(|&text| text.to_owned()).collect();
    let xml = format!("<worksheet><sheetData>{rows}</sheetData><x><c r=\"A1\"/></x></worksheet>");
    cells(&xml, &strings)
}

fn value(cells: &Cells, at: &str) -> Result<Option<StoredValue>> {
    Ok(cells.get(at.parse()?).and_then(|cell| cell.value.clone()))
}

fn number(text: &str) -> Result<Option<StoredValue>> {
    Ok(Some(StoredValue::Number(text.parse()?)))
}

fn text(text: &str) -> StoredValue {
    StoredValue::Text(text.to_owned())
}

#[test]
fn test_cells_reads_every_kind_of_value() -> Result<()> {
    let cells = read(
        concat!(
            r#"<row r="2"><c r="A2" t="s"><v>1</v></c><c r="B2" s="3"><v>-1.5</v></c>"#,
            r#"<c r="C2" t="b"><v>1</v></c><c r="D2" t="e"><v>#DIV/0!</v></c>"#,
            r#"<c r="E2" t="str"><f>A2</f><v>a &amp; b</v></c><c r="F2" s="1"/>"#,
            r#"<c r="G2" t="inlineStr"><is><r><t>in</t></r><r><t> line</t></r></is></c></row>"#,
        ),
        &["zero", "one"],
    )?;
    assert_eq!(value(&cells, "A2")?, Some(text("one")));
    assert_eq!(value(&cells, "B2")?, number("-1.5")?);
    assert_eq!(value(&cells, "C2")?, Some(StoredValue::Bool(true)));
    assert_eq!(
        value(&cells, "D2")?,
        Some(StoredValue::Error("#DIV/0!".to_owned()))
    );
    assert_eq!(value(&cells, "E2")?, Some(text("a & b")));
    assert_eq!(cells.get("F2".parse()?), None, "only formatted");
    assert_eq!(value(&cells, "G2")?, Some(text("in line")));
    assert_eq!(cells.iter().count(), 6);
    Ok(())
}

#[test]
fn test_cells_counts_on_without_references() -> Result<()> {
    let cells = read(
        r#"<row r="3"><c r="B3"><v>1</v></c><c><v>2</v></c></row><row><c><v>3</v></c></row>"#,
        &[],
    )?;
    assert_eq!(value(&cells, "C3")?, number("2")?);
    assert_eq!(value(&cells, "A4")?, number("3")?);
    Ok(())
}

#[test]
fn test_cells_removes_the_noise_of_binary_numbers() -> Result<()> {
    let cells = read(
        concat!(
            r#"<row r="1"><c r="A1"><v>8816287.5999999996</v></c>"#,
            r#"<c r="B1"><v>7.0000000000000007E-2</v></c><c r="C1"><v>1E+300</v></c></row>"#,
        ),
        &[],
    )?;
    assert_eq!(value(&cells, "A1")?, number("8816287.6")?);
    assert_eq!(value(&cells, "B1")?, number("0.07")?);
    assert_eq!(
        value(&cells, "C1")?,
        Some(StoredValue::Error("1E+300".to_owned()))
    );
    Ok(())
}

#[test]
fn test_cells_tells_own_formulas_from_shared_ones() -> Result<()> {
    let cells = read(
        concat!(
            r#"<row r="1"><c r="A1"><f>2*AVERAGE(Info!$T$4:$V$4)&amp;"&lt;"</f><v>1</v></c>"#,
            r#"<c r="B1"><f t="shared" ref="B1:C1" si="0">A1</f><v>1</v></c>"#,
            r#"<c r="C1"><f t="shared" si="0"/></c>"#,
            r#"<c r="D1"><f t="array" ref="D1:D2">A1</f><v>1</v></c></row>"#,
        ),
        &[],
    )?;
    let formula = |at: &str| -> Result<_> {
        Ok(cells.get(at.parse()?).and_then(|cell| cell.formula.clone()))
    };
    assert_eq!(
        formula("A1")?,
        Some(StoredFormula::Own(
            r#"2*AVERAGE(Info!$T$4:$V$4)&"<""#.to_owned()
        ))
    );
    for at in ["B1", "C1", "D1"] {
        assert_eq!(formula(at)?, Some(StoredFormula::Shared), "{at}");
    }
    Ok(())
}

#[test]
fn test_cells_refuses_damaged_content() {
    for row in [
        r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#,
        r#"<row r="1"><c r="A1"><v>one</v></c></row>"#,
        r#"<row r="1"><c r="1A"><v>1</v></c></row>"#,
    ] {
        assert!(read(row, &[]).is_err(), "{row}");
    }
}

#[test]
fn test_strings_joins_runs_and_skips_phonetics() -> Result<()> {
    let xml = concat!(
        r#"<sst><si><t xml:space="preserve"> a &amp; b </t></si><si/>"#,
        r"<si><r><t>one</t></r><r><rPr/><t> two</t></r><rPh><t>no</t></rPh></si>",
        r"<si><t>line_x000D_&#10;_x005F_x0041_</t></si></sst>",
    );
    assert_eq!(strings(xml)?, [" a & b ", "", "one two", "line\r\n_x0041_"]);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// Fifteen significant digits are what Excel keeps of a typed number.
    #[test]
    fn test_cells_reads_back_amounts(cents in -99_999_999_999_999_i64..=99_999_999_999_999) {
        let amount = rust_decimal::Decimal::new(cents, 2);
        // How Excel stores it: a binary number, with 17 digits.
        let stored: f64 = amount.to_string().parse()?;
        let rows = format!(r#"<row r="1"><c r="A1"><v>{stored:.16e}</v></c></row>"#);
        let cells = read(&rows, &[]).map_err(|error| TestCaseError::fail(error.to_string()))?;
        let cell = cells.get(CellRef::new(1, 1)?).and_then(|cell| cell.value.clone());
        prop_assert_eq!(cell, Some(StoredValue::Number(amount)));
    }
}
