//! Builds small PDFs. A letter is 4.5 points wide.

use std::fmt::Write;

use anyhow::{Context, Result};

/// What draws a page.
fn content(text: &str) -> Result<String> {
    let mut content = String::new();
    for line in text.lines() {
        let (top, cells) = line.split_once(" | ").context("no cells")?;
        let base = 800 - top.parse::<i32>()?;
        for cell in cells.split(" | ") {
            let (left, text) = cell.split_once(' ').context("no text")?;
            write!(content, "BT /F 9 Tf {left} {base} Td (")?;
            // One byte per letter, as Windows writes Western languages.
            for letter in text.chars() {
                write!(content, "\\{:03o}", u8::try_from(u32::from(letter))?)?;
            }
            content.push_str(") Tj ET\n");
        }
    }
    Ok(content)
}

/// A PDF. A line is its height, then its cells, each with its left edge. An
/// empty line starts a page.
pub(crate) fn pdf(text: &str) -> Result<Vec<u8>> {
    let pages: Vec<&str> = text.split("\n\n").collect();
    // Each page has two objects behind the first three.
    let places = (4..).step_by(2).take(pages.len());
    let kids: Vec<String> = places.clone().map(|at| format!("{at} 0 R")).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_owned(),
    ];
    for (at, text) in places.zip(pages) {
        let content = content(text)?;
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /Contents {} 0 R /Resources << /Font << /F 3 0 R >> >> \
             >>",
            at + 1
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    let mut pdf = "%PDF-1.4\n".to_owned();
    let mut places = String::new();
    for (number, object) in (1..).zip(&objects) {
        writeln!(places, "{:010} 00000 n ", pdf.len())?;
        write!(pdf, "{number} 0 obj\n{object}\nendobj\n")?;
    }
    let table = pdf.len();
    let count = objects.len() + 1;
    write!(
        pdf,
        "xref\n0 {count}\n0000000000 65535 f \n{places}trailer\n<< /Size {count} /Root 1 0 R \
         >>\nstartxref\n{table}\n%%EOF\n"
    )?;
    Ok(pdf.into_bytes())
}
