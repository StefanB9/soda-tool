//! The program text of a workbook's Power Query queries.

use std::io::Read;

use anyhow::Result;
use base64::{Engine, engine::general_purpose::STANDARD};

use crate::{
    error::ExcelError,
    package::{Package, archive},
    xml::damaged,
};

/// Where Excel keeps the queries inside the part with them.
const PROGRAM: &str = "Formulas/Section1.m";
/// The queries' element. Its text is base64: a version and a length of four
/// bytes each, then a zip file of that length.
const ELEMENT: &str = "DataMashup";

/// The text of all queries; `None` if the workbook has none.
pub(crate) fn queries(package: &Package) -> Result<Option<String>> {
    for name in package.names()? {
        if !name.starts_with("customXml/item") {
            continue;
        }
        let xml = decode(&package.content(&name)?)?;
        if let Some(text) = element(&xml) {
            return program(text).map(Some);
        }
    }
    Ok(None)
}

/// A part's text: UTF-16 if it starts with that mark, or else UTF-8.
fn decode(bytes: &[u8]) -> Result<String> {
    let Some(wide) = bytes.strip_prefix(&[0xFF, 0xFE]) else {
        return Ok(str::from_utf8(bytes).map_err(damaged)?.to_owned());
    };
    let (units, _) = wide.as_chunks::<2>();
    let units: Vec<u16> = units.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    Ok(String::from_utf16(&units).map_err(damaged)?)
}

/// The element's text. It has neither children nor escaped characters.
fn element(xml: &str) -> Option<&str> {
    let (_, rest) = xml.split_once(&format!("<{ELEMENT}"))?;
    let (_, text) = rest.split_once('>')?;
    Some(text.split_once('<')?.0.trim())
}

fn program(text: &str) -> Result<String> {
    let bytes = STANDARD.decode(text).map_err(damaged)?;
    let short = || ExcelError::Damaged("the queries are cut off".to_owned());
    let (_, rest) = bytes.split_first_chunk::<4>().ok_or_else(short)?;
    let (length, rest) = rest.split_first_chunk::<4>().ok_or_else(short)?;
    let length = usize::try_from(u32::from_le_bytes(*length)).map_err(damaged)?;
    let bytes = rest.get(..length).ok_or_else(short)?;
    let mut archive = archive(bytes)?;
    let mut part = archive.by_name(PROGRAM).map_err(damaged)?;
    let mut program = String::new();
    part.read_to_string(&mut program).map_err(damaged)?;
    Ok(program.trim_start_matches('\u{feff}').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::test_support::package;

    const QUERIES: &str = "section Section1;\n\nshared Ä = 1;";

    fn mashup(program: &[u8]) -> String {
        let length = u32::try_from(program.len()).unwrap_or_default();
        let mut bytes = vec![0; 4];
        bytes.extend(length.to_le_bytes());
        bytes.extend(program);
        bytes.extend(b"permissions");
        format!(
            "<?xml version=\"1.0\"?><DataMashup xmlns=\"x\">{}</DataMashup>",
            STANDARD.encode(bytes)
        )
    }

    fn read(part: &[u8]) -> Result<Option<String>> {
        let other: &[u8] = b"<other/>";
        queries(&Package::open(package(&[
            ("customXml/item1.xml", other),
            ("customXml/item2.xml", part),
        ])?)?)
    }

    #[test]
    fn test_queries_reads_both_encodings() -> Result<()> {
        let xml = mashup(&package(&[(PROGRAM, QUERIES)])?);
        assert_eq!(read(xml.as_bytes())?.as_deref(), Some(QUERIES));
        let mut wide = vec![0xFF, 0xFE];
        wide.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(read(&wide)?.as_deref(), Some(QUERIES));
        Ok(())
    }

    #[test]
    fn test_queries_tells_none_from_damaged() -> Result<()> {
        assert_eq!(read(b"<nothing/>")?, None);
        for broken in [
            mashup(b"no zip"),
            "<DataMashup>AAAA</DataMashup>".to_owned(),
            "<DataMashup>?</DataMashup>".to_owned(),
        ] {
            let error = read(broken.as_bytes()).err();
            assert!(
                error.is_some_and(|error| error.is::<ExcelError>()),
                "{broken}"
            );
        }
        Ok(())
    }
}
