//! Reads supplementary agreements: one condition as a list of fields.

use super::{
    super::{
        Contract, ContractError, ContractLine, ContractTerm, Offer, Supplement, TermColumns,
        values::{self, amount, dates, has_figures, share},
    },
    starts, text,
};
use crate::{
    calculate::Invoicing,
    calendar::{date, day, last_day},
    output::OutputKind,
};

const HEADING: &str = "supplementary agreement";
const PARTIES: &str = "i. parties";
const TERMS: &str = "ii. terms";
const SIGNATURES: &str = "iii. sign";
/// Edges of the same column differ by less.
const SAME_COLUMN: f64 = 20.;

/// What the rows of the table are called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Description,
    Invoicing,
    Date,
    Amount,
    Comments,
}

const FIELDS: [(&str, Field); 6] = [
    ("title", Field::Title),
    ("description", Field::Description),
    ("invoicing", Field::Invoicing),
    ("invoice date", Field::Date),
    ("net invoice amount", Field::Amount),
    ("additional comments", Field::Comments),
];

/// The agreement's number if a line is the heading of one; a contract's text
/// can start with the same words.
fn heading(line: &ContractLine) -> Option<String> {
    let text = text(line);
    let start = text.get(..HEADING.len())?;
    let rest = text.get(HEADING.len()..)?.trim();
    if !start.eq_ignore_ascii_case(HEADING) {
        return None;
    }
    let number = rest.trim_start_matches(|c: char| !c.is_ascii_digit());
    let word = rest.strip_suffix(number)?.trim();
    let is_word = ["", "no", "no.", "nr.", "#"].contains(&word.to_lowercase().as_str());
    let is_number = !number.contains(char::is_whitespace);
    (is_word && is_number).then(|| number.to_owned())
}

pub(super) fn is_heading(line: &ContractLine) -> bool {
    heading(line).is_some()
}

/// True if the table is complete, so that the next page is another one's.
pub(super) fn is_complete(lines: &[&ContractLine]) -> bool {
    lines.iter().any(|line| starts(line, &[SIGNATURES]))
}

/// The lines between two headings.
fn part<'a>(lines: &'a [&'a ContractLine], from: &str, to: &str) -> &'a [&'a ContractLine] {
    let start = lines.iter().position(|line| starts(line, &[from]));
    let own = lines
        .get(start.map_or(lines.len(), |start| start + 1)..)
        .unwrap_or_default();
    let end = own.iter().position(|line| starts(line, &[to]));
    own.get(..end.unwrap_or(own.len())).unwrap_or(own)
}

/// The first line of the column that is called "Supplier".
fn supplier(lines: &[&ContractLine]) -> Option<String> {
    let parties = part(lines, PARTIES, TERMS);
    let mut cells = parties.iter().flat_map(|line| &line.cells);
    let named = cells.find(|cell| {
        let text = cell.text.to_lowercase();
        text.contains("in the following") && text.contains("supplier")
    })?;
    let mut cells = parties.iter().flat_map(|line| &line.cells);
    let name = cells.find(|cell| (cell.left - named.left).abs() < SAME_COLUMN)?;
    let name = name.text.trim();
    (!std::ptr::eq(name, named.text.trim()) && !name.is_empty()).then(|| name.to_owned())
}

/// The table's rows: what each is called and the lines of its value.
struct Rows(Vec<(String, Option<Field>, Vec<String>)>);

impl Rows {
    fn read(lines: &[&ContractLine]) -> Result<Self, ContractError> {
        let table = part(lines, TERMS, SIGNATURES);
        let title = table.iter().find(|line| starts(line, &["title"]));
        let title = title.and_then(|line| line.cells.get(1));
        let Some(title) = title else {
            return Err(ContractError::OtherLayout("Title"));
        };
        let start = title.left - SAME_COLUMN;
        let mut rows: Vec<(String, Option<Field>, Vec<String>)> = Vec::new();
        for line in table {
            let is_value = |left: f64| left >= start;
            let texts = |values: bool| -> String {
                let cells = line.cells.iter();
                let cells = cells.filter(|cell| is_value(cell.left) == values);
                let cells: Vec<&str> = cells.map(|cell| cell.text.trim()).collect();
                cells.join(" ")
            };
            let (label, value) = (texts(false), texts(true));
            if !label.is_empty() {
                let lower = label.to_lowercase();
                let field = FIELDS.iter().find(|(name, _)| lower.starts_with(name));
                rows.push((label, field.map(|(_, field)| *field), Vec::new()));
            }
            if let Some((.., values)) = rows.last_mut()
                && !value.is_empty()
            {
                values.push(value);
            }
        }
        Ok(Self(rows))
    }

    fn lines(&self, field: Field) -> &[String] {
        let row = self.0.iter().find(|(_, own, _)| *own == Some(field));
        row.map_or(&[], |(.., lines)| lines.as_slice())
    }

    fn value(&self, field: Field) -> String {
        self.lines(field).join(" ").trim().to_owned()
    }

    /// Every row that is not empty, as it is written.
    fn words(&self) -> impl Iterator<Item = (Option<Field>, String)> {
        let rows = self.0.iter().filter(|(.., lines)| !lines.is_empty());
        rows.map(|(label, field, lines)| (*field, format!("{label}: {}", lines.join(" "))))
    }

    /// What is marked with "x"; `None` if that is not exactly one.
    fn kind(&self) -> Option<OutputKind> {
        let mut marked = self.lines(Field::Invoicing).iter().filter_map(|line| {
            let (mark, name) = line.trim().strip_prefix('[')?.split_once(']')?;
            mark.trim()
                .eq_ignore_ascii_case("x")
                .then(|| name.trim().to_lowercase())
        });
        let only = marked.next().filter(|_| marked.next().is_none())?;
        if only.starts_with("service") {
            Some(OutputKind::Service)
        } else if only.starts_with("purchase price reduction") {
            Some(OutputKind::PriceReduction)
        } else {
            None
        }
    }
}

/// The day of an invoice date. One that a month does not have is its last.
fn due(written: &str) -> Option<u32> {
    if let [day] = dates(written).as_slice() {
        return Some(*day);
    }
    let mut parts = written.trim().split('.').map(str::trim);
    let own: u8 = parts.next()?.parse().ok()?;
    let (month, year) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let is_past_the_end = (29..=31).contains(&own) && (1..=12).contains(&month);
    let is_date = is_past_the_end && parts.next().is_none() && day(year, month, own).is_none();
    is_date.then(|| last_day(year, month))?
}

/// An amount or a share with its currency.
fn offer(written: &str) -> Option<(Offer, String)> {
    if let Some(share) = share(written) {
        return Some((Offer::Share(share), String::new()));
    }
    let number = written.replace(['£', '$'], "");
    let amount = amount(&number)?;
    let letters: String = written
        .chars()
        .filter(char::is_ascii_alphabetic)
        .map(|letter| letter.to_ascii_uppercase())
        .collect();
    let signs = [('€', "EUR"), ('£', "GBP"), ('$', "USD")];
    let sign = signs.iter().find(|(sign, _)| written.contains(*sign));
    let currency = sign.map_or(letters, |(_, currency)| (*currency).to_owned());
    Some((Offer::Amount(amount.normalize()), currency))
}

/// Reads the agreement that starts with its heading.
pub(super) fn read(lines: &[&ContractLine]) -> Result<Contract, ContractError> {
    let rows = Rows::read(lines)?;
    let words: Vec<(Option<Field>, String)> = rows.words().collect();
    if words.iter().any(|(_, line)| line.contains('\u{FFFD}')) {
        return Err(ContractError::Letters);
    }
    let name = rows.value(Field::Title);
    if name.is_empty() {
        return Err(ContractError::OtherLayout("Title"));
    }
    let offer = offer(&rows.value(Field::Amount));
    let (offer, currency) = offer.ok_or(ContractError::OtherLayout("Net Invoice Amount"))?;
    let kind = rows.kind();
    let says_amount = |line: &str| {
        let same = |word: &str| {
            let word = word.trim_end_matches(['.', ',', ';']);
            values::amount(word).map(Offer::Amount).as_ref() == Some(&offer)
        };
        line.split_whitespace().any(same)
    };
    let to_read = words.iter().filter(|(field, line)| match field {
        // The description repeats the amount.
        Some(Field::Description) => has_figures(line) && !says_amount(line),
        Some(Field::Comments) => {
            let own = rows.value(Field::Comments).to_lowercase();
            !["none", "-", "n/a", "no"].contains(&own.as_str())
        }
        Some(Field::Invoicing) => kind.is_none(),
        Some(Field::Title | Field::Date | Field::Amount) => false,
        None => true,
    });
    let to_read = to_read.map(|(_, line)| line.clone()).collect();
    let written = rows.value(Field::Date);
    let due = due(&written);
    let quarter = due
        .and_then(date)
        .map(|(year, month, _)| (year, month.div_ceil(3)));
    let number = lines.first().and_then(|line| heading(line));
    Ok(Contract {
        part: 1,
        supplier: supplier(lines),
        from: quarter.and_then(|(year, quarter)| day(year, 3 * quarter - 2, 1)),
        until: quarter.and_then(|(year, quarter)| last_day(year, 3 * quarter)),
        extended: false,
        supplement: Some(Supplement {
            number: number.filter(|number| !number.is_empty()),
            date: written,
            due,
        }),
        terms: vec![ContractTerm {
            name,
            range: None,
            offer,
            currency,
            invoicing: Some(Invoicing::OneOff(quarter.map(|(_, quarter)| quarter))),
            kind,
            interpolated: false,
            own_period: false,
            words: words.into_iter().map(|(_, line)| line).collect(),
            columns: TermColumns::default(),
        }],
        to_read,
        columns: Vec::new(),
    })
}
