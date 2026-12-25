//! Follows a page's drawing commands to find where each letter stands.

use std::collections::HashMap;

use anyhow::{Context, Result};
use lopdf::{Dictionary, Document, Object, ObjectId, content::Content};

use super::font::{Font, number};

/// Drawings can contain others; a damaged file could never end.
const DEEPEST: usize = 8;
/// Text that is not drawn, as scanners lay it over a picture.
const INVISIBLE: f64 = 3.;

/// A letter on a page. Heights grow upwards.
#[derive(Debug, Clone)]
pub(super) struct Glyph {
    pub(super) left: f64,
    pub(super) right: f64,
    pub(super) base: f64,
    pub(super) size: f64,
    pub(super) text: String,
}

/// `[a b c d e f]`, as PDF writes a change of position, scale and angle.
type Matrix = [f64; 6];

const SAME: Matrix = [1., 0., 0., 1., 0., 0.];

/// First `m`, then `n`.
fn then(m: Matrix, n: Matrix) -> Matrix {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

fn moved(matrix: Matrix, x: f64, y: f64) -> Matrix {
    then([1., 0., 0., 1., x, y], matrix)
}

/// How text is drawn; `q` keeps it and `Q` brings it back.
#[derive(Clone)]
struct State {
    page: Matrix,
    font: Vec<u8>,
    size: f64,
    letter_gap: f64,
    word_gap: f64,
    stretch: f64,
    leading: f64,
    rise: f64,
    mode: f64,
}

/// The letters of a page.
pub(super) fn of_page(document: &Document, page: ObjectId) -> Result<Vec<Glyph>> {
    let content = document
        .get_page_content(page)
        .context("its content is damaged")?;
    let (own, inherited) = document
        .get_page_resources(page)
        .context("its resources are damaged")?;
    let inherited = inherited
        .into_iter()
        .filter_map(|id| document.get_dictionary(id).ok());
    let resources: Vec<&Dictionary> = own.into_iter().chain(inherited).collect();
    let mut glyphs = Vec::new();
    draw(document, &content, &resources, SAME, 0, &mut glyphs)?;
    Ok(glyphs)
}

/// Finds a font or drawing by its name.
fn find<'a>(
    document: &'a Document,
    resources: &[&'a Dictionary],
    kind: &[u8],
    name: &[u8],
) -> Option<&'a Object> {
    resources.iter().find_map(|resources| {
        let kind = resources.get_deref(kind, document).ok()?.as_dict().ok()?;
        kind.get_deref(name, document).ok()
    })
}

fn draw(
    document: &Document,
    content: &[u8],
    resources: &[&Dictionary],
    page: Matrix,
    depth: usize,
    glyphs: &mut Vec<Glyph>,
) -> Result<()> {
    let content = Content::decode(content).context("its commands are damaged")?;
    let mut fonts: HashMap<Vec<u8>, Option<Font<'_>>> = HashMap::new();
    let mut state = State {
        page,
        font: Vec::new(),
        size: 0.,
        letter_gap: 0.,
        word_gap: 0.,
        stretch: 1.,
        leading: 0.,
        rise: 0.,
        mode: 0.,
    };
    let mut kept = Vec::new();
    // Where the next letter and the current line start.
    let (mut text, mut line) = (SAME, SAME);
    for operation in &content.operations {
        let operands = operation.operands.as_slice();
        let value = |at: usize| operands.get(at).and_then(number).unwrap_or_default();
        let matrix = || [value(0), value(1), value(2), value(3), value(4), value(5)];
        match operation.operator.as_str() {
            "q" => kept.push(state.clone()),
            "Q" => state = kept.pop().unwrap_or(state),
            "cm" => state.page = then(matrix(), state.page),
            "BT" => (text, line) = (SAME, SAME),
            "Tf" => {
                if let Some(Ok(name)) = operands.first().map(Object::as_name) {
                    name.clone_into(&mut state.font);
                    fonts.entry(name.to_owned()).or_insert_with(|| {
                        let font = find(document, resources, b"Font", name)?;
                        Some(Font::new(document, font.as_dict().ok()?))
                    });
                }
                state.size = value(1);
            }
            "Tc" => state.letter_gap = value(0),
            "Tw" => state.word_gap = value(0),
            "Tz" => state.stretch = value(0) / 100.,
            "TL" => state.leading = value(0),
            "Ts" => state.rise = value(0),
            "Tr" => state.mode = value(0),
            "Tm" => (text, line) = (matrix(), matrix()),
            "Td" | "TD" => {
                if operation.operator == "TD" {
                    state.leading = -value(1);
                }
                line = moved(line, value(0), value(1));
                text = line;
            }
            "T*" | "'" | "\"" => {
                line = moved(line, 0., -state.leading);
                text = line;
                if operation.operator == "\"" {
                    (state.word_gap, state.letter_gap) = (value(0), value(1));
                }
            }
            _ => {}
        }
        let font = fonts.get(&state.font).and_then(Option::as_ref);
        match operation.operator.as_str() {
            "Tj" | "'" | "\"" => write(operands.last(), font, &state, &mut text, glyphs),
            "TJ" => {
                let parts = operands.first().and_then(|parts| parts.as_array().ok());
                for part in parts.into_iter().flatten() {
                    if let Some(back) = number(part) {
                        text = moved(text, -back / 1000. * state.size * state.stretch, 0.);
                    } else {
                        write(Some(part), font, &state, &mut text, glyphs);
                    }
                }
            }
            "Do" if depth < DEEPEST => {
                let name = operands.first().and_then(|name| name.as_name().ok());
                let form = name.and_then(|name| find(document, resources, b"XObject", name));
                let Some(form) = form.and_then(|form| form.as_stream().ok()) else {
                    continue;
                };
                // Pictures are drawn with the same command.
                if form.dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Form") {
                    continue;
                }
                let content = form
                    .get_plain_content()
                    .context("a drawing on it is damaged")?;
                let own = form.dict.get_deref(b"Resources", document);
                let own = own.and_then(Object::as_dict).ok();
                let resources: Vec<_> = own.into_iter().chain(resources.iter().copied()).collect();
                let place = form.dict.get_deref(b"Matrix", document);
                let place = place.and_then(Object::as_array).ok().and_then(|place| {
                    let place: Vec<f64> = place.iter().filter_map(number).collect();
                    Matrix::try_from(place).ok()
                });
                let page = then(place.unwrap_or(SAME), state.page);
                draw(document, &content, &resources, page, depth + 1, glyphs)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Writes a text and moves on behind it.
fn write(
    string: Option<&Object>,
    font: Option<&Font<'_>>,
    state: &State,
    text: &mut Matrix,
    glyphs: &mut Vec<Glyph>,
) {
    let (Some(Ok(string)), Some(font)) = (string.map(Object::as_str), font) else {
        return;
    };
    for (letter, width, is_space) in font.letters(string) {
        let own = [
            state.size * state.stretch,
            0.,
            0.,
            state.size,
            0.,
            state.rise,
        ];
        let place = then(own, then(*text, state.page));
        // Stamps along the margin are no lines.
        let upright = place[0] > 0. && place[1].abs() < place[0] / 100.;
        if upright && state.mode < INVISIBLE {
            glyphs.push(Glyph {
                left: place[4],
                right: place[4] + width * place[0],
                base: place[5],
                size: place[3].abs(),
                text: letter,
            });
        }
        let gap = state.letter_gap + if is_space { state.word_gap } else { 0. };
        *text = moved(*text, (width * state.size + gap) * state.stretch, 0.);
    }
}
