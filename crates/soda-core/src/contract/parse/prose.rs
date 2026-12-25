//! Reads the parts of a contract that are sentences.

use super::{
    super::{ContractLine, values},
    EXAMPLE, OTHER, PERIOD, contains, starts, text,
};

/// The paragraphs below "Other conditions" that have figures.
pub(super) fn paragraphs(lines: &[&ContractLine]) -> Vec<String> {
    let mut found: Vec<(f64, String)> = Vec::new();
    let own = lines
        .iter()
        .skip_while(|line| !contains(line, &OTHER))
        .skip(1);
    let own = own.take_while(|line| {
        // The next page starts at the top again.
        !contains(line, &PERIOD) && !contains(line, &EXAMPLE)
    });
    let mut line_height = f64::INFINITY;
    let mut last: Option<f64> = None;
    for line in own {
        let whole = text(line);
        let is_page_number = whole.split_once('/').is_some_and(|(page, of)| {
            page.trim().parse::<u8>().is_ok() && of.trim().parse::<u8>().is_ok()
        });
        if is_page_number {
            continue;
        }
        let step = last.map_or(f64::INFINITY, |last| line.top - last);
        // Lines of a paragraph are closer than paragraphs; dashes title them.
        let titled = whole
            .split_once(" - ")
            .is_some_and(|(title, _)| title.chars().count() < 80);
        if step > 0. {
            line_height = line_height.min(step);
        }
        let follows = step > 0. && step < 1.25 * line_height && !titled;
        match found.last_mut() {
            Some((_, paragraph)) if follows => {
                paragraph.push(' ');
                paragraph.push_str(&whole);
            }
            _ => found.push((line.top, whole)),
        }
        last = Some(line.top);
    }
    found
        .into_iter()
        .map(|(_, paragraph)| paragraph)
        .filter(|paragraph| values::has_figures(paragraph))
        .collect()
}

/// The sentences about how long the contract is valid.
pub(super) fn period(lines: &[&ContractLine]) -> String {
    let own = lines
        .iter()
        .skip_while(|line| !contains(line, &PERIOD))
        .skip(1);
    // The signatures follow; their dates say nothing about the term.
    let own =
        own.take_while(|line| line.cells.len() == 1 && !starts(line, &["supplier", "lieferant"]));
    own.map(|line| text(line)).collect::<Vec<_>>().join(" ")
}
