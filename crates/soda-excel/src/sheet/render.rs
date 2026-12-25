//! Writes the XML of cells and rows.

use crate::cell::{CellRef, CellValue};

/// The most a cell holds, in UTF-16 units.
const MAX_TEXT: usize = 32_767;

/// The most a formula holds, in characters.
const MAX_FORMULA: usize = 8192;

/// True if Excel takes the text as a formula's content.
pub(super) fn is_valid_formula(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('=')
        && text.chars().count() <= MAX_FORMULA
        && is_valid_text(text)
}

/// True if a cell can hold the text and XML 1.0 can write it.
pub(super) fn is_valid_text(text: &str) -> bool {
    text.encode_utf16().count() <= MAX_TEXT
        && text.chars().all(|c| {
            !matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
        })
}

/// A cell; "" for an empty one without a style.
pub(super) fn cell(prefix: &str, at: CellRef, style: Option<&str>, value: &CellValue) -> String {
    let style = style.map_or_else(String::new, |style| format!(" s=\"{style}\""));
    let (kind, content) = match value {
        CellValue::Empty if style.is_empty() => return String::new(),
        CellValue::Empty => return format!("<{prefix}c r=\"{at}\"{style}/>"),
        CellValue::Number(number) => ("", format!("<{prefix}v>{number}</{prefix}v>")),
        // Without a value: an old result would be wrong.
        CellValue::Formula { text, .. } => (
            "",
            format!(
                "<{prefix}f>{}</{prefix}f>",
                quick_xml::escape::partial_escape(text.as_str())
            ),
        ),
        CellValue::Text(text) => (
            " t=\"inlineStr\"",
            format!(
                "<{prefix}is><{prefix}t xml:space=\"preserve\">{}</{prefix}t></{prefix}is>",
                escape(text)
            ),
        ),
    };
    format!("<{prefix}c r=\"{at}\"{style}{kind}>{content}</{prefix}c>")
}

/// A row around its cells.
pub(super) fn row(prefix: &str, number: u32, cells: &str) -> String {
    format!("<{prefix}row r=\"{number}\">{cells}</{prefix}row>")
}

/// Escapes for XML and for Excel, which reads `_x0041_` as `A`.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for (index, c) in text.char_indices() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            // XML readers turn a plain carriage return into a line feed.
            '\r' => escaped.push_str("_x000D_"),
            '_' if is_excel_escape(&text[index..]) => escaped.push_str("_x005F_"),
            _ => escaped.push(c),
        }
    }
    escaped
}

/// True for `_x` and four hexadecimal digits and `_`.
fn is_excel_escape(text: &str) -> bool {
    text.as_bytes().get(..7).is_some_and(|start| {
        start.starts_with(b"_x")
            && start.ends_with(b"_")
            && start[2..6].iter().all(u8::is_ascii_hexdigit)
    })
}
