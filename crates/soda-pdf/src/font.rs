//! The letters of a font: their text and widths.

use std::collections::HashMap;

use lopdf::{Dictionary, Document, Encoding, Object};

/// Stands for a letter whose text is not known.
const UNKNOWN: &str = "\u{FFFD}";
/// The width of a letter if the file doesn't say it, in 1/1000 of its size.
const USUAL_WIDTH: f64 = 500.;

/// A number of any kind.
pub(super) fn number(object: &Object) -> Option<f64> {
    match object {
        // SAFETY: positions and widths are far below 2^52.
        #[expect(clippy::cast_precision_loss, reason = "positions are small")]
        Object::Integer(number) => Some(*number as f64),
        Object::Real(number) => Some(f64::from(*number)),
        _ => None,
    }
}

/// A font of a page.
pub(super) struct Font<'a> {
    /// `None` if its letters have no known text.
    encoding: Option<Encoding<'a>>,
    /// The bytes of a letter's code.
    bytes: usize,
    widths: HashMap<u32, f64>,
    other_width: f64,
}

impl<'a> Font<'a> {
    pub(super) fn new(document: &'a Document, font: &'a Dictionary) -> Self {
        let composite = font.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Type0");
        let encoding = font.get_font_encoding(document).ok();
        if composite {
            let (widths, other_width) = composite_widths(document, font);
            return Self {
                // Without a map to Unicode its codes mean nothing.
                encoding: encoding
                    .filter(|encoding| matches!(encoding, Encoding::UnicodeMapEncoding(_))),
                bytes: 2,
                widths,
                other_width,
            };
        }
        let first = font.get_deref(b"FirstChar", document).ok();
        let first = first.and_then(|first| u32::try_from(first.as_i64().ok()?).ok());
        let widths = font
            .get_deref(b"Widths", document)
            .and_then(Object::as_array);
        let widths = match (first, widths) {
            (Some(first), Ok(widths)) => (first..).zip(widths.iter().filter_map(number)).collect(),
            _ => HashMap::new(),
        };
        Self {
            encoding,
            bytes: 1,
            widths,
            other_width: USUAL_WIDTH,
        }
    }

    /// The letters of a text: each with its text, its width as a share of the
    /// size, and whether it is a space that word spacing applies to.
    pub(super) fn letters(&self, text: &[u8]) -> impl Iterator<Item = (String, f64, bool)> {
        text.chunks(self.bytes).map(|code| {
            let number = code
                .iter()
                .fold(0, |number, byte| (number << 8) | u32::from(*byte));
            let letter = self
                .encoding
                .as_ref()
                .and_then(|encoding| encoding.bytes_to_string(code).ok())
                .filter(|letter| !letter.is_empty())
                .unwrap_or_else(|| UNKNOWN.to_owned());
            let width = self.widths.get(&number).unwrap_or(&self.other_width);
            (letter, width / 1000., code == b" ")
        })
    }
}

/// The widths of a font with two bytes per letter, and that of all others.
fn composite_widths(document: &Document, font: &Dictionary) -> (HashMap<u32, f64>, f64) {
    let letters = font
        .get_deref(b"DescendantFonts", document)
        .and_then(Object::as_array)
        .ok()
        .and_then(|fonts| document.dereference(fonts.first()?).ok()?.1.as_dict().ok());
    let Some(letters) = letters else {
        return (HashMap::new(), USUAL_WIDTH);
    };
    let other = letters.get_deref(b"DW", document).ok();
    let other = other.and_then(number).unwrap_or(1000.);
    let list = letters.get_deref(b"W", document).and_then(Object::as_array);
    let mut widths = HashMap::new();
    let mut rest = list.map_or(&[] as &[Object], Vec::as_slice);
    let code = |object: &Object| u32::try_from(object.as_i64().ok()?).ok();
    // Either `first [width width …]` or `first last width`.
    while let [first, second, after @ ..] = rest {
        let Some(first) = code(first) else {
            break;
        };
        let second = document.dereference(second).map_or(second, |found| found.1);
        if let Object::Array(own) = second {
            widths.extend((first..).zip(own.iter().filter_map(number)));
            rest = after;
        } else if let (Some(last), [width, after @ ..]) = (code(second), after) {
            if let Some(width) = number(width) {
                // Codes have two bytes; a damaged file could name more.
                widths.extend((first..=last.min(0xFFFF)).map(|code| (code, width)));
            }
            rest = after;
        } else {
            break;
        }
    }
    (widths, other)
}
