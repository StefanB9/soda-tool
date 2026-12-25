//! Builds small PDFs. A letter is 4.5 points wide.

use std::fmt::Write;

use anyhow::{Context, Result};

/// A PDF with one page. A line is its height, then its cells, each with its
/// left edge.
pub(crate) fn pdf(text: &str) -> Result<Vec<u8>> {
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
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F 5 0 R >> >> >>"
            .to_owned(),
        format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_owned(),
    ];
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
