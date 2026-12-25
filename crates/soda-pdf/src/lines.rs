//! Puts single letters together to lines and cells.

use super::{Cell, Line, glyphs::Glyph};

/// Letters whose heights differ less than this share of their size are in the
/// same line.
const SAME_LINE: f64 = 0.35;
/// A gap of this share of the size separates words.
const WORD: f64 = 0.15;
/// A gap of this share of the size separates cells.
const CELL: f64 = 1.;

/// The lines of a page.
pub(super) fn of_glyphs(mut glyphs: Vec<Glyph>) -> Vec<Line> {
    // A space says nothing that its gap does not.
    glyphs.retain(|glyph| !glyph.text.trim().is_empty());
    glyphs.sort_by(|a, b| b.base.total_cmp(&a.base));
    let Some(top) = glyphs.first().map(|glyph| glyph.base) else {
        return Vec::new();
    };
    let mut lines: Vec<Vec<Glyph>> = Vec::new();
    for glyph in glyphs {
        let same = lines
            .last()
            .and_then(|line| line.first())
            .is_some_and(|first| first.base - glyph.base < SAME_LINE * first.size.max(glyph.size));
        match lines.last_mut() {
            Some(line) if same => line.push(glyph),
            _ => lines.push(vec![glyph]),
        }
    }
    lines
        .into_iter()
        .map(|line| Line {
            top: line.first().map_or(0., |first| top - first.base),
            cells: cells(line),
        })
        .collect()
}

fn cells(mut line: Vec<Glyph>) -> Vec<Cell> {
    line.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut cells: Vec<Cell> = Vec::new();
    for glyph in line {
        if let Some(cell) = cells.last_mut()
            && glyph.left - cell.right < CELL * glyph.size
        {
            if glyph.left - cell.right > WORD * glyph.size {
                cell.text.push(' ');
            }
            cell.text.push_str(&glyph.text);
            cell.right = cell.right.max(glyph.right);
        } else {
            cells.push(Cell {
                left: glyph.left,
                right: glyph.right,
                text: glyph.text,
            });
        }
    }
    cells
}
