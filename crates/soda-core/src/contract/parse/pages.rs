//! Finds the conditions among the pages of a file.

use super::{
    super::{Contract, ContractError, ContractLine, ContractPage},
    BASE, CURRENCY, FOOTNOTES, OFF_INVOICE, ON_INVOICE, TOTAL, read_table, starts, supplement,
};

/// The electronic signature prints this on every page.
const STAMP: &str = "docusign envelope";

/// A page with its number.
type Page<'a> = (usize, &'a ContractPage);

/// Reads every table with conditions that uses the template, from top to
/// bottom, and then the supplementary agreements, or says why one cannot be
/// read. There is always at least one result.
pub fn read_contracts(pages: &[ContractPage]) -> Vec<Result<Contract, ContractError>> {
    let (others, agreements) = split_agreements(pages);
    if agreements.is_empty() {
        return read_tables(&others);
    }
    let mut agreements: Vec<_> = agreements
        .iter()
        .map(|lines| supplement::read(lines))
        .collect();
    let mut found = read_tables(&others);
    // Other pages, such as an attachment, need no conditions.
    if let [Err(error)] = found.as_slice() {
        let is_unread = matches!(error, ContractError::OtherLayout(part) if *part != ON_INVOICE.0);
        if !is_unread && *error != ContractError::Letters {
            found.clear();
            let pictures = others
                .iter()
                .filter(|(_, page)| own_lines(page).next().is_none());
            let first = agreements.iter_mut().find_map(|one| one.as_mut().ok());
            if let Some(first) = first {
                first
                    .to_read
                    .extend(pictures.map(|(number, _)| picture(*number)));
            }
        }
    }
    found.append(&mut agreements);
    found
}

fn own_lines(page: &ContractPage) -> impl Iterator<Item = &ContractLine> {
    page.lines.iter().filter(|line| !starts(line, &[STAMP]))
}

fn picture(number: usize) -> String {
    format!("Page {number} is empty or only a picture. Check it yourself.")
}

/// Takes the lines of each supplementary agreement out of the pages.
fn split_agreements(pages: &[ContractPage]) -> (Vec<Page<'_>>, Vec<Vec<&ContractLine>>) {
    let mut others = Vec::new();
    let mut agreements: Vec<Vec<&ContractLine>> = Vec::new();
    for (number, page) in (1..).zip(pages) {
        let goes_on = agreements
            .last()
            .is_some_and(|own| !supplement::is_complete(own));
        let has_text = own_lines(page).next().is_some();
        let is_agreement = page.lines.iter().any(supplement::is_heading);
        if !is_agreement && (!goes_on || !has_text) {
            others.push((number, page));
            continue;
        }
        for line in own_lines(page) {
            if supplement::is_heading(line) {
                agreements.push(Vec::new());
            }
            // What stands above the first heading is a letterhead.
            if let Some(own) = agreements.last_mut() {
                own.push(line);
            }
        }
    }
    (others, agreements)
}

fn read_tables(pages: &[Page<'_>]) -> Vec<Result<Contract, ContractError>> {
    let mut lines: Vec<&ContractLine> = Vec::new();
    // Where each page starts.
    let mut starts_at = Vec::with_capacity(pages.len());
    let mut pictures = Vec::new();
    for (number, page) in pages {
        starts_at.push(lines.len());
        lines.extend(own_lines(page));
        if starts_at.last() == Some(&lines.len()) {
            pictures.push(*number);
        }
    }
    if lines.is_empty() {
        return vec![Err(ContractError::NoText)];
    }
    let (tables, others) = tables(&lines);
    if tables.is_empty() && others.is_empty() {
        let read = read_table(&[], &lines);
        let is_hidden =
            !pictures.is_empty() && !lines.iter().any(|line| starts(line, &ON_INVOICE.1));
        return vec![if is_hidden {
            Err(ContractError::Pictures)
        } else {
            read
        }];
    }
    // A table's part starts with its page, which has the title.
    let mut begins: Vec<usize> = Vec::with_capacity(tables.len());
    for (index, table) in tables.iter().enumerate() {
        let page = starts_at.iter().copied().filter(|start| start <= table);
        let page = page.max().unwrap_or_default();
        let is_first_there = index == 0 || tables.get(index - 1).is_some_and(|last| *last < page);
        begins.push(if is_first_there { page } else { *table });
    }
    let ends = begins.iter().copied().skip(1).chain([lines.len()]);
    let read = begins.iter().zip(ends).map(|(begin, end)| {
        let (earlier, own) = lines.split_at(*begin);
        (
            *begin,
            read_table(earlier, own.get(..end - begin).unwrap_or(own)),
        )
    });
    let unread = others
        .into_iter()
        .map(|at| (at, Err(ContractError::OtherLayout(ON_INVOICE.0))));
    let mut found: Vec<(usize, Result<Contract, ContractError>)> = read.chain(unread).collect();
    found.sort_by_key(|(at, _)| *at);
    let mut found: Vec<_> = found.into_iter().map(|(_, contract)| contract).collect();
    for (part, contract) in (1..).zip(&mut found) {
        if let Ok(contract) = contract {
            contract.part = part;
        }
    }
    // Such a page can have conditions as well.
    if let Some(first) = found.iter_mut().find_map(|contract| contract.as_mut().ok()) {
        let notes = pictures.into_iter().map(picture);
        first.to_read.splice(0..0, notes);
    }
    found
}

/// Where the tables start, and where there seem to be others that do not
/// start as usual. The text can mention the headings, too.
fn tables(lines: &[&ContractLine]) -> (Vec<usize>, Vec<usize>) {
    let all = |words: &[&str]| -> Vec<usize> {
        let lines = lines.iter().enumerate();
        lines
            .filter(|(_, line)| starts(line, words))
            .map(|(at, _)| at)
            .collect()
    };
    let headings = all(&ON_INVOICE.1);
    let parts = [BASE, CURRENCY, OFF_INVOICE, TOTAL, FOOTNOTES].map(|part| all(&part.1));
    let ends = headings.iter().copied().skip(1).chain([lines.len()]);
    let tables: Vec<usize> = headings
        .iter()
        .copied()
        .zip(ends)
        .filter(|(start, end)| {
            let has = |part: &&Vec<usize>| part.iter().any(|at| start < at && at < end);
            parts.iter().filter(has).count() >= 2
        })
        .map(|(start, _)| start)
        .collect();
    let [_, _, off_invoice, totals, _] = &parts;
    let mut others = Vec::new();
    // Each total ends a table; the first one behind a start is that table's.
    let mut last = 0;
    for total in totals {
        let within = |at: &&usize| last <= **at && **at < *total;
        if !tables.iter().any(|at| within(&at))
            && let Some(at) = off_invoice.iter().find(within)
        {
            others.push(*at);
        }
        last = *total;
    }
    (tables, others)
}
