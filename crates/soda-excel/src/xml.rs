//! Small helpers on top of `quick-xml`.

use std::{borrow::Cow, ops::Range};

use anyhow::Result;
use quick_xml::{
    Reader,
    escape::{escape, unescape},
    events::BytesStart,
};

use crate::error::ExcelError;

/// How a rewritten tag ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tag {
    /// `<name>`
    Open,
    /// `<name/>`
    Empty,
}

/// Wraps a parser error: the file is damaged.
pub(crate) fn damaged(error: impl std::fmt::Display) -> ExcelError {
    ExcelError::Damaged(error.to_string())
}

/// Where the reader is in its text: the end of the last event.
pub(crate) fn position(reader: &Reader<&[u8]>) -> Result<usize> {
    Ok(usize::try_from(reader.buffer_position())?)
}

/// A name's namespace prefix with its colon, or "".
pub(crate) fn prefix(name: &str) -> &str {
    name.find(':').map_or("", |colon| &name[..=colon])
}

/// An attribute's value with entities resolved.
pub(crate) fn attribute<'a>(tag: &'a BytesStart<'_>, name: &str) -> Result<Option<Cow<'a, str>>> {
    for attribute in tag.attributes() {
        let attribute = attribute.map_err(damaged)?;
        if attribute.key.0 == name {
            let value = match attribute.value {
                Cow::Borrowed(raw) => unescape(raw).map_err(damaged)?,
                Cow::Owned(raw) => Cow::Owned(unescape(&raw).map_err(damaged)?.into_owned()),
            };
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// The text between two tags with entities resolved.
pub(crate) fn content(xml: &str, range: Range<usize>) -> Result<String> {
    Ok(unescape(&xml[range]).map_err(damaged)?.into_owned())
}

/// Writes the tag again with one attribute set, or removed for `None`. The
/// other attributes keep their text and order.
pub(crate) fn with_attribute(
    tag: &BytesStart<'_>,
    name: &str,
    value: Option<&str>,
    ending: Tag,
) -> Result<String> {
    let mut value = value;
    let mut text = String::with_capacity(tag.len() + 32);
    text.push('<');
    text.push_str(tag.name().0);
    for attribute in tag.attributes() {
        let attribute = attribute.map_err(damaged)?;
        let raw = if attribute.key.0 == name {
            match value.take() {
                Some(value) => Cow::Owned(escape(value).into_owned()),
                None => continue,
            }
        } else {
            attribute.value
        };
        push_attribute(&mut text, attribute.key.0, &raw);
    }
    if let Some(value) = value {
        push_attribute(&mut text, name, &escape(value));
    }
    text.push_str(match ending {
        Tag::Open => ">",
        Tag::Empty => "/>",
    });
    Ok(text)
}

/// Adds an attribute whose value is already escaped.
fn push_attribute(text: &mut String, name: &str, raw: &str) {
    // A raw value holds a double quote only if it was in single quotes.
    let quote = if raw.contains('"') { '\'' } else { '"' };
    text.push(' ');
    text.push_str(name);
    text.push('=');
    text.push(quote);
    text.push_str(raw);
    text.push(quote);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(text: &str) -> BytesStart<'_> {
        BytesStart::from_content(text, text.find(' ').unwrap_or(text.len()))
    }

    #[test]
    fn test_attribute_resolves_entities() -> Result<()> {
        let tag = tag(r#"sheet name="A &amp; B" r:id="rId1""#);
        assert_eq!(attribute(&tag, "name")?.as_deref(), Some("A & B"));
        assert_eq!(attribute(&tag, "r:id")?.as_deref(), Some("rId1"));
        assert_eq!(attribute(&tag, "id")?, None);
        Ok(())
    }

    #[test]
    fn test_with_attribute_keeps_the_others_as_written() -> Result<()> {
        let tag = tag(r#"x:row r="7" spans="1:3" note='a "b" &amp; c'"#);
        assert_eq!(
            with_attribute(&tag, "spans", None, Tag::Open)?,
            r#"<x:row r="7" note='a "b" &amp; c'>"#
        );
        assert_eq!(
            with_attribute(&tag, "r", Some("8"), Tag::Empty)?,
            r#"<x:row r="8" spans="1:3" note='a "b" &amp; c'/>"#
        );
        assert_eq!(
            with_attribute(&tag, "ht", Some("9"), Tag::Open)?,
            r#"<x:row r="7" spans="1:3" note='a "b" &amp; c' ht="9">"#
        );
        Ok(())
    }
}
