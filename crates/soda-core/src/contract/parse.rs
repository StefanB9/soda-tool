//! Recognises the parts of the template.

mod prose;
mod rows;

use self::{
    prose::{paragraphs, period},
    rows::Rows,
};
use super::{Contract, ContractCell, ContractError, ContractLine, ContractPage, values};
use crate::output::OutputKind;

/// The electronic signature prints this on every page.
const STAMP: &str = "docusign envelope";

/// A part of the template starts with one of these words.
type Heading = (&'static str, [&'static str; 2]);

const ON_INVOICE: Heading = ("Conditions I", ["conditions i (", "kondition i ("]);
const BASE: Heading = ("Base (Price list)", ["base (price", "basis (preis"]);
const CURRENCY: Heading = ("Currency", ["currency", "währung"]);
const OFF_INVOICE: Heading = ("Conditions III", ["conditions iii", "kondition iii"]);
const TOTAL: Heading = ("Net III", ["net iii", "netto iii"]);
const FOOTNOTES: Heading = ("Footnotes", ["footnotes", "fußnoten"]);
const OTHER: [&str; 2] = ["other conditions", "sonstige konditionen"];
const PERIOD: [&str; 2] = ["term of the agreement", "laufzeit der vereinbarung"];
const EXAMPLE: [&str; 2] = [
    "interpolated bonus example",
    "beispiel interpolierter bonus",
];
const EXPECTED: [&str; 2] = ["expected bonus", "erwartete bonus"];

/// A column of values.
struct Column {
    center: f64,
    currency: String,
    /// The products it is for; `None` for all.
    range: Option<String>,
}

/// The value columns, from left to right.
struct Columns {
    all: Vec<Column>,
    /// Values start behind this place.
    start: f64,
}

impl Columns {
    /// The column that a cell stands in.
    fn of(&self, cell: &ContractCell) -> Option<usize> {
        let center = cell.center();
        if center < self.start {
            return None;
        }
        let distance = |column: &Column| (column.center - center).abs();
        let nearest = self
            .all
            .iter()
            .enumerate()
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)));
        nearest.map(|(index, _)| index)
    }
}

fn text(line: &ContractLine) -> String {
    let cells: Vec<&str> = line.cells.iter().map(|cell| cell.text.as_str()).collect();
    cells.join("  ")
}

fn starts(line: &ContractLine, words: &[&str]) -> bool {
    line.cells.first().is_some_and(|cell| {
        let text = cell.text.to_lowercase();
        words.iter().any(|word| text.starts_with(word))
    })
}

fn contains(line: &ContractLine, words: &[&str]) -> bool {
    let text = text(line).to_lowercase();
    words.iter().any(|word| text.contains(word))
}

/// Splits lines at a heading; the heading's line comes first behind it.
fn split<'a>(
    lines: &'a [&'a ContractLine],
    heading: Heading,
) -> Result<(&'a [&'a ContractLine], &'a [&'a ContractLine]), ContractError> {
    let at = lines.iter().position(|line| starts(line, &heading.1));
    at.map(|at| lines.split_at(at))
        .ok_or(ContractError::OtherLayout(heading.0))
}

/// Reads a contract that uses the template.
pub fn read_contract(pages: &[ContractPage]) -> Result<Contract, ContractError> {
    let own = |page: &ContractPage| page.lines.iter().any(|line| !starts(line, &[STAMP]));
    if !pages.first().is_some_and(own) {
        return Err(ContractError::NoText);
    }
    let lines: Vec<&ContractLine> = pages
        .iter()
        .flat_map(|page| &page.lines)
        .filter(|line| !starts(line, &[STAMP]))
        .collect();
    let (title, rest) = split(&lines, ON_INVOICE)?;
    let (_, table) = split(rest, OFF_INVOICE)?;
    let columns = columns(rest)?;
    let (off_invoice, rest) = split(table, TOTAL)?;
    let (_, rest) = split(rest, FOOTNOTES)?;
    if off_invoice
        .iter()
        .any(|line| text(line).contains('\u{FFFD}'))
    {
        return Err(ContractError::Letters);
    }
    let notes = Notes::read(rest);
    let mut rows = Rows::new(&columns, &notes);
    for line in off_invoice.iter().skip(1) {
        rows.add(line);
    }
    let (terms, mut to_read) = rows.finish();
    to_read.extend(paragraphs(rest));
    let period = period(rest);
    let mut days = values::dates(&period).into_iter();
    Ok(Contract {
        supplier: supplier(title),
        from: days.next(),
        until: days.next(),
        extended: period.to_lowercase().contains("automati"),
        terms,
        to_read,
    })
}

/// The supplier's name in the first sentence.
fn supplier(title: &[&ContractLine]) -> Option<String> {
    let title: Vec<String> = title.iter().map(|line| text(line)).collect();
    let title = title.join(" ");
    let name = if let Some((_, rest)) = title.split_once("signed with ") {
        // The name can contain "on" itself; the date comes last.
        let mut ends = rest.match_indices(" on ");
        let is_date = |at: usize| rest[at + 4..].starts_with(|c: char| c.is_ascii_digit());
        let end = ends.find(|(at, _)| is_date(*at))?.0;
        &rest[..end]
    } else {
        let (_, rest) = title.split_once("Rahmenvereinbarung mit ")?;
        rest.split_once(", welche")?.0
    };
    let name = name.trim().trim_matches(['"', '„', '“']);
    (!name.is_empty()).then(|| name.to_owned())
}

/// Finds the value columns by their currencies, and what they are for.
fn columns(lines: &[&ContractLine]) -> Result<Columns, ContractError> {
    let (_, currency) = split(lines, CURRENCY)?;
    let currencies = currency.first().map(|line| line.cells.as_slice());
    let currencies = currencies.and_then(<[_]>::split_first);
    let Some((_, currencies @ [first, ..])) = currencies else {
        return Err(ContractError::OtherLayout(CURRENCY.0));
    };
    let gap = match currencies {
        [first, second, ..] => second.center() - first.center(),
        _ => 100.,
    };
    let mut columns = Columns {
        all: currencies
            .iter()
            .map(|cell| Column {
                center: cell.center(),
                currency: cell.text.trim().to_owned(),
                range: None,
            })
            .collect(),
        start: first.center() - gap / 2.,
    };
    let (names, _) = split(lines, BASE)?;
    for cell in names.iter().skip(1).flat_map(|line| &line.cells) {
        let column = columns.of(cell);
        let Some(column) = column.and_then(|column| columns.all.get_mut(column)) else {
            continue;
        };
        // A long name goes on in the next line.
        let name = column.range.get_or_insert_default();
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(cell.text.trim());
    }
    for column in &mut columns.all {
        let all = |name: &String| ["all", "alle"].contains(&name.to_lowercase().as_str());
        if column.range.as_ref().is_some_and(all) {
            column.range = None;
        }
    }
    Ok(columns)
}

/// What the numbers behind a name mean.
struct Notes(Vec<(u8, String)>);

impl Notes {
    fn read(lines: &[&ContractLine]) -> Self {
        let end = |line: &&&ContractLine| !contains(line, &OTHER) && !contains(line, &PERIOD);
        let lines: Vec<_> = lines.iter().skip(1).take_while(end).collect();
        let mut numbers: Vec<(u8, f64)> = Vec::new();
        let mut texts: Vec<(f64, String)> = Vec::new();
        for line in lines {
            let whole = text(line);
            let number = whole.split_once(')').and_then(|(number, rest)| {
                Some((number.trim().parse::<u8>().ok()?, rest.trim().to_owned()))
            });
            let rest = number.map_or(whole.clone(), |(number, rest)| {
                numbers.push((number, line.top));
                rest
            });
            if !rest.is_empty() {
                texts.push((line.top, rest.to_lowercase()));
            }
        }
        // Numbers and texts are printed at slightly different heights.
        let nearest = |top: f64| {
            let distance = |text: &&(f64, String)| (text.0 - top).abs();
            texts
                .iter()
                .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        };
        let notes = numbers.into_iter();
        Self(
            notes
                .filter_map(|(number, top)| Some((number, nearest(top)?.1.clone())))
                .collect(),
        )
    }

    fn says(&self, numbers: &[u8], words: &[&str]) -> bool {
        self.0.iter().any(|(number, text)| {
            numbers.contains(number) && words.iter().any(|word| text.starts_with(word))
        })
    }

    fn kind(&self, numbers: &[u8]) -> Option<OutputKind> {
        let reduction = [
            "considered as purchase price reduction",
            "abrechnung als entgeltminderung",
        ];
        let service = ["considered as service", "abrechnung als service"];
        match (self.says(numbers, &reduction), self.says(numbers, &service)) {
            (true, false) => Some(OutputKind::PriceReduction),
            (false, true) => Some(OutputKind::Service),
            _ => None,
        }
    }
}
