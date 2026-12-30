//! Reads the conditions of an agreement that stand in its annex.

use super::{
    super::{
        Contract, ContractCell, ContractError, ContractLine, ContractTerm, Offer, TermColumns,
        values::{has_figures, invoicing},
    },
    supplement::{kind_of, offer},
    text,
};

/// Lines of the same heading or paragraph are closer than this.
const NEAR: f64 = 20.;

/// What the columns of a list are called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    Name,
    Amount,
    Base,
    Company,
    Payment,
    Kind,
}

/// The first words of the headings.
const HEADINGS: [(&str, Column); 6] = [
    ("condition", Column::Name),
    ("net invoice", Column::Amount),
    ("base reference", Column::Base),
    ("invoice legal", Column::Company),
    ("payment", Column::Payment),
    ("invoicing", Column::Kind),
];
/// How headings go on in the next line.
const MORE: [&str; 3] = ["amount", "entity", "details"];

/// The columns with their middles.
struct Headings(Vec<(Column, f64)>);

impl Headings {
    /// Finds the headings; also gives how many lines they end behind.
    fn find(lines: &[&ContractLine]) -> Option<(Self, usize)> {
        let known = |cell: &ContractCell| {
            let text = cell.text.trim().to_lowercase();
            let mut all = HEADINGS.iter();
            all.find(|(word, _)| text.starts_with(word))
                .map(|(_, column)| *column)
        };
        let is_heading = |line: &&ContractLine| {
            line.cells.iter().all(|cell| {
                let text = cell.text.trim().to_lowercase();
                known(cell).is_some() || MORE.contains(&text.as_str())
            })
        };
        let first = lines.iter().position(is_heading)?;
        let own: Vec<_> = lines
            .iter()
            .skip(first)
            .take_while(|line| is_heading(line))
            .collect();
        let cells = own.iter().flat_map(|line| &line.cells);
        let found: Vec<_> = cells
            .filter_map(|cell| Some((known(cell)?, cell.center())))
            .collect();
        let has = |column| found.iter().any(|(own, _)| *own == column);
        let is_complete = has(Column::Name) && has(Column::Amount) && has(Column::Kind);
        is_complete.then(|| (Self(found), first + own.len()))
    }

    fn of(&self, cell: &ContractCell) -> Option<Column> {
        let distance = |center: &f64| (center - cell.center()).abs();
        let nearest = self.0.iter();
        let nearest = nearest.min_by(|a, b| distance(&a.1).total_cmp(&distance(&b.1)));
        nearest.map(|(column, _)| *column)
    }

    /// The text of a column in some lines.
    fn text(&self, lines: &[&ContractLine], column: Column) -> String {
        let cells = lines.iter().flat_map(|line| &line.cells);
        let cells = cells.filter(|cell| self.of(cell) == Some(column));
        let texts: Vec<&str> = cells.map(|cell| cell.text.trim()).collect();
        texts.join(" ")
    }
}

/// True for a line that only has the numbers of footnotes.
pub(super) fn is_note(line: &ContractLine) -> bool {
    !line.cells.is_empty()
        && line
            .cells
            .iter()
            .all(|cell| !note_numbers(&cell.text).is_empty())
}

/// The numbers of footnotes such as "1)3)"; none if there is other text.
pub(super) fn note_numbers(text: &str) -> Vec<u8> {
    let Some(numbers) = text.trim().strip_suffix(')') else {
        return Vec::new();
    };
    let numbers: Option<Vec<u8>> = numbers
        .split(')')
        .map(|own| own.trim().parse().ok())
        .collect();
    numbers.unwrap_or_default()
}

/// The place behind the largest gap between two lines.
fn largest_gap(lines: &[&ContractLine], from: usize, to: usize) -> usize {
    let gap = |at: &usize| match (lines.get(at - 1), lines.get(*at)) {
        (Some(above), Some(below)) => below.top - above.top,
        _ => 0.,
    };
    let best = (from + 1..=to).max_by(|a, b| gap(a).total_cmp(&gap(b)));
    best.unwrap_or(to)
}

/// Splits the lines of a list into its rows and what stands below. Each row
/// has one value, in any of its lines.
fn rows<'a, 'b>(
    lines: &'b [&'a ContractLine],
    headings: &Headings,
) -> (Vec<&'b [&'a ContractLine]>, &'b [&'a ContractLine]) {
    // The heights of the values that can be read.
    let of_value = |line: &&&ContractLine| {
        let mut cells = line.cells.iter();
        cells.any(|cell| headings.of(cell) == Some(Column::Amount) && offer(&cell.text).is_some())
    };
    let read: Vec<f64> = lines.iter().filter(of_value).map(|line| line.top).collect();
    let is_value = |line: &&ContractLine| {
        let mut cells = line.cells.iter();
        let has_text = cells.any(|cell| headings.of(cell) == Some(Column::Amount));
        // Such as "per year" below an amount, or else "to be agreed".
        let is_near = read.iter().any(|top| (top - line.top).abs() < NEAR);
        read.contains(&line.top) || has_text && !is_near
    };
    let values: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| is_value(line))
        .map(|(at, _)| at)
        .collect();
    let Some(last) = values.last() else {
        return (Vec::new(), lines);
    };
    let mut starts = vec![0];
    starts.extend(
        values
            .array_windows()
            .map(|[a, b]| largest_gap(lines, *a, *b)),
    );
    // The last row ends before the first gap that is as large as those between
    // rows.
    let gap = |at: usize| match (lines.get(at - 1), lines.get(at)) {
        (Some(above), Some(below)) => below.top - above.top,
        _ => f64::INFINITY,
    };
    let between = starts.iter().skip(1).map(|at| gap(*at));
    let limit = between.fold(NEAR, f64::min);
    let end = (last + 1..=lines.len())
        .find(|at| gap(*at) >= limit || gap(*at) < 0.)
        .unwrap_or(lines.len());
    let ends = starts.iter().skip(1).copied().chain([end]);
    let rows = starts.iter().zip(ends);
    (
        rows.filter_map(|(start, end)| lines.get(*start..end))
            .collect(),
        lines.get(end..).unwrap_or_default(),
    )
}

/// The paragraphs that have figures.
fn paragraphs(lines: &[&ContractLine]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut last = f64::NEG_INFINITY;
    for line in lines {
        match found.last_mut() {
            Some(own) if (0. ..NEAR).contains(&(line.top - last)) => {
                own.push(' ');
                own.push_str(&text(line));
            }
            _ => found.push(text(line)),
        }
        last = line.top;
    }
    found.retain(|text| has_figures(text));
    found
}

/// A name with its dashes written in one way.
fn name(text: &str) -> String {
    let parts: Vec<&str> = text.split('–').map(str::trim).collect();
    parts.join(" - ")
}

/// Reads a list with a condition per row into the contract that its title
/// page describes. `pages` are the annex's pages with their numbers.
pub(super) fn read_list(
    mut contract: Contract,
    pages: &[(usize, Vec<&ContractLine>)],
) -> Result<Contract, ContractError> {
    let mut found: Vec<(ContractTerm, String)> = Vec::new();
    let mut is_list = false;
    for (number, lines) in pages {
        let Some((headings, start)) = Headings::find(lines) else {
            let mut cells = lines.iter().flat_map(|line| &line.cells);
            if is_list && cells.any(|cell| has_figures(&cell.text) && offer(&cell.text).is_some()) {
                contract.to_read.push(format!(
                    "Page {number} can have more conditions. Check it yourself."
                ));
            }
            continue;
        };
        is_list = true;
        let body = lines.iter().skip(start).filter(|line| !is_note(line));
        let body: Vec<&ContractLine> = body.copied().collect();
        if body.iter().any(|line| text(line).contains('\u{FFFD}')) {
            return Err(ContractError::Letters);
        }
        let (rows, below) = rows(&body, &headings);
        for lines in rows {
            let own = |column| headings.text(lines, column);
            let Some((offer, currency)) = offer(&own(Column::Amount)) else {
                let words: Vec<String> = lines.iter().map(|line| text(line)).collect();
                contract.to_read.push(words.join(" "));
                continue;
            };
            let words = [
                ("Condition", Column::Name),
                ("Net invoice amount", Column::Amount),
                ("Base reference", Column::Base),
                ("Invoice legal entity", Column::Company),
                ("Payment details", Column::Payment),
                ("Invoicing", Column::Kind),
            ];
            let words = words.map(|(name, column)| (name, own(column)));
            let words = words.into_iter().filter(|(_, text)| !text.is_empty());
            let term = ContractTerm {
                name: name(&own(Column::Name)),
                range: None,
                offer,
                currency,
                invoicing: invoicing(&own(Column::Payment)),
                kind: kind_of(&own(Column::Kind)),
                interpolated: false,
                own_period: false,
                words: words
                    .map(|(name, text)| format!("{name}: {text}"))
                    .collect(),
                columns: TermColumns::default(),
                once: None,
                limit: None,
            };
            found.push((term, own(Column::Company)));
        }
        contract.to_read.extend(paragraphs(below));
    }
    if !is_list {
        return Err(ContractError::OtherLayout("Annex"));
    }
    contract.terms = apart(found);
    Ok(contract)
}

/// Says which company a condition is for if there are several, and gives
/// shares the currency that all amounts have.
fn apart(found: Vec<(ContractTerm, String)>) -> Vec<ContractTerm> {
    let several = found
        .windows(2)
        .any(|two| matches!(two, [a, b] if a.1 != b.1));
    let mut currencies: Vec<String> = found
        .iter()
        .filter(|(term, _)| matches!(term.offer, Offer::Amount(_)))
        .map(|(term, _)| term.currency.clone())
        .collect();
    currencies.dedup();
    let currency = match currencies.as_slice() {
        [only] => only.clone(),
        _ => String::new(),
    };
    let found = found.into_iter();
    found
        .map(|(mut term, company)| {
            let is_named = term.name.to_lowercase().contains(&company.to_lowercase());
            term.range = (several && !is_named && !company.is_empty()).then_some(company);
            if matches!(term.offer, Offer::Share(_)) {
                term.currency.clone_from(&currency);
            }
            term
        })
        .collect()
}
