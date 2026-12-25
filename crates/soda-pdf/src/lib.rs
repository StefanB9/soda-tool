//! Reads the text of a PDF with its positions, as lines of cells.

mod font;
mod glyphs;
mod lines;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, ensure};
use lopdf::Document;

/// The most pages of a file that are read.
const MOST_PAGES: usize = 100;

/// Text without a gap in it. Positions are in points, 1/72 inch.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// Where it starts.
    pub left: f64,
    /// Where it ends.
    pub right: f64,
    /// The text; a letter that cannot be read is U+FFFD.
    pub text: String,
}

/// Cells at the same height, from left to right.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The distance from the page's first line.
    pub top: f64,
    /// The cells.
    pub cells: Vec<Cell>,
}

/// A page's lines from top to bottom; none if it is only a picture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    /// The lines.
    pub lines: Vec<Line>,
}

/// Reads all pages of a file.
pub fn read(bytes: &[u8]) -> Result<Vec<Page>> {
    let document = Document::load_mem(bytes).context("this is no PDF that can be read")?;
    let pages = document.get_pages();
    ensure!(!pages.is_empty(), "the PDF has no pages");
    pages
        .into_iter()
        .take(MOST_PAGES)
        .map(|(number, page)| {
            let glyphs = glyphs::of_page(&document, page)
                .with_context(|| format!("cannot read page {number} of the PDF"))?;
            Ok(Page {
                lines: lines::of_glyphs(glyphs),
            })
        })
        .collect()
}
