//! The table of texts that cells share.

use anyhow::Result;
use quick_xml::{Reader, events::Event};

use crate::xml::{content, damaged, position};

/// Reads the shared text table's XML.
pub(crate) fn strings(xml: &str) -> Result<Vec<String>> {
    let mut reader = Reader::from_str(xml);
    let mut strings = Vec::new();
    let mut current = String::new();
    let mut start = 0;
    // Reading aids for Japanese text are not part of it.
    let mut phonetic = false;
    loop {
        let before = position(&reader)?;
        match reader.read_event().map_err(damaged)? {
            Event::Start(tag) => {
                phonetic |= tag.local_name().as_ref() == "rPh";
                start = position(&reader)?;
            }
            Event::Empty(tag) if tag.local_name().as_ref() == "si" => strings.push(String::new()),
            Event::End(tag) => match tag.local_name().as_ref() {
                "t" if !phonetic => current.push_str(&content(xml, start..before)?),
                "rPh" => phonetic = false,
                "si" => strings.push(decode(&std::mem::take(&mut current))),
                _ => {}
            },
            Event::Eof => return Ok(strings),
            _ => {}
        }
    }
}

/// Resolves Excel's own escapes: `_x000D_` is a carriage return.
pub(super) fn decode(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        let (plain, escape) = rest.split_at(at);
        decoded.push_str(plain);
        let character = escape
            .get(2..6)
            .filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .filter(|_| escape.as_bytes().get(6) == Some(&b'_'))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .and_then(char::from_u32);
        if let Some(character) = character {
            decoded.push(character);
            rest = &escape[7..];
        } else {
            decoded.push_str("_x");
            rest = &escape[2..];
        }
    }
    decoded.push_str(rest);
    decoded
}
