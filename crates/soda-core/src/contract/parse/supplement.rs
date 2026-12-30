//! Reads supplementary agreements: a list of fields about one condition, about
//! one with several dates, or about conditions in an annex.

use super::{
    super::{
        Contract, ContractError, ContractLine, ContractTerm, Offer, Once, Supplement, TermColumns,
        values::{self, amount, dates, has_figures, share},
    },
    starts, text,
};
use crate::{
    amount::amount_text,
    calculate::Invoicing,
    calendar::{date, day, last_day},
    output::OutputKind,
};

/// Each part of the template starts with one of these words.
const HEADING: [&str; 2] = ["supplementary agreement", "zusatzvereinbarung"];
const PARTIES: [&str; 2] = ["i. parties", "i. vertragspartner"];
const TERMS: [&str; 2] = ["ii. terms", "ii. konditionen"];
const SIGNATURES: [&str; 2] = ["iii. sign", "iii. unterschrift"];
/// What follows the name of the supplier's column.
const SUPPLIER: [(&str, &str); 2] = [
    ("in the following", "supplier"),
    ("im folgenden", "lieferant"),
];
/// Values that leave the rest to an annex.
const ANNEX: [&str; 6] = [
    "see annex",
    "see attach",
    "see appendix",
    "siehe anlage",
    "siehe anhang",
    "siehe annex",
];
/// Edges of the same column differ by less.
const SAME_COLUMN: f64 = 20.;
/// Something has to happen first.
const IF: [&str; 4] = ["if", "wenn", "falls", "sofern"];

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

/// The first one that fits counts.
const FIELDS: [(&str, Field); 12] = [
    ("title", Field::Title),
    ("description", Field::Description),
    ("invoicing", Field::Invoicing),
    ("invoice date", Field::Date),
    ("net invoice amount", Field::Amount),
    ("additional comments", Field::Comments),
    ("bezeichnung", Field::Title),
    ("beschreibung", Field::Description),
    ("abrechnungszeitpunkt", Field::Date),
    ("abrechnung", Field::Invoicing),
    ("netto-rechnungswert", Field::Amount),
    ("zusätzliche", Field::Comments),
];

/// The agreement's number if a line is the heading of one; a contract's text
/// can start with the same words.
fn heading(line: &ContractLine) -> Option<String> {
    let text = text(line);
    let rest = HEADING.iter().find_map(|heading| {
        let start = text.get(..heading.len())?;
        let is_heading = start.eq_ignore_ascii_case(heading);
        is_heading.then(|| text.get(heading.len()..))?
    })?;
    let rest = rest.replace(['[', ']'], "");
    let rest = rest.trim();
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
    lines.iter().any(|line| starts(line, &SIGNATURES))
}

/// The lines between two headings.
fn part<'a>(lines: &'a [&'a ContractLine], from: &[&str], to: &[&str]) -> &'a [&'a ContractLine] {
    let start = lines.iter().position(|line| starts(line, from));
    let own = lines
        .get(start.map_or(lines.len(), |start| start + 1)..)
        .unwrap_or_default();
    let end = own.iter().position(|line| starts(line, to));
    own.get(..end.unwrap_or(own.len())).unwrap_or(own)
}

/// The first line of the column that is called "Supplier", or else of the
/// left one, where the template has the supplier.
fn supplier(lines: &[&ContractLine]) -> Option<String> {
    let parties = part(lines, &PARTIES, &TERMS);
    let mut cells = parties.iter().flat_map(|line| &line.cells);
    let named = cells.find(|cell| {
        let text = cell.text.to_lowercase();
        let mut words = SUPPLIER.iter();
        words.any(|(before, name)| text.contains(before) && text.contains(name))
    });
    let mut cells = parties.iter().flat_map(|line| &line.cells);
    let name = match named {
        Some(named) => cells
            .find(|cell| (cell.left - named.left).abs() < SAME_COLUMN)
            .filter(|cell| !std::ptr::eq(*cell, named))?,
        None => parties.first()?.cells.first()?,
    };
    let name = name.text.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// True for the number at the end of a page.
fn is_page_number(line: &ContractLine) -> bool {
    let [cell] = line.cells.as_slice() else {
        return false;
    };
    let text = cell.text.trim();
    (1..=3).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The table's rows: what each is called and the lines of its value.
struct Rows(Vec<(String, Option<Field>, Vec<String>)>);

impl Rows {
    fn read(lines: &[&ContractLine]) -> Result<Self, ContractError> {
        let table = part(lines, &TERMS, &SIGNATURES);
        let title = table
            .iter()
            .find(|line| starts(line, &["title", "bezeichnung"]));
        let title = title.and_then(|line| line.cells.get(1));
        let Some(title) = title else {
            return Err(ContractError::OtherLayout("Title"));
        };
        let start = title.left - SAME_COLUMN;
        let mut rows: Vec<(String, Option<Field>, Vec<String>)> = Vec::new();
        for line in table.iter().filter(|line| !is_page_number(line)) {
            let is_value = |left: f64| left >= start;
            let texts = |values: bool| -> String {
                let cells = line.cells.iter();
                let cells = cells.filter(|cell| is_value(cell.left) == values);
                let cells: Vec<&str> = cells.map(|cell| cell.text.trim()).collect();
                cells.join(" ")
            };
            let (label, value) = (texts(false), texts(true));
            // Such as "(participation fee)" below the label.
            if !label.is_empty() && !label.starts_with('(') {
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

    /// What is marked with "x", or what is written if there are no boxes;
    /// `None` if that is not exactly one.
    fn kind(&self) -> Option<OutputKind> {
        let lines = self.lines(Field::Invoicing);
        if !lines.iter().any(|line| line.contains('[')) {
            return kind_of(&lines.join(" "));
        }
        let mut marked = lines.iter().filter_map(|line| {
            let (mark, name) = line.trim().strip_prefix('[')?.split_once(']')?;
            mark.trim().eq_ignore_ascii_case("x").then_some(name)
        });
        kind_of(marked.next().filter(|_| marked.next().is_none())?)
    }

    /// True if an annex has the conditions.
    fn has_annex(&self) -> bool {
        let value = self.value(Field::Amount).to_lowercase();
        ANNEX.iter().any(|words| value.starts_with(words))
    }
}

/// What a text about the invoice starts with.
pub(super) fn kind_of(text: &str) -> Option<OutputKind> {
    let text = text.trim().to_lowercase();
    if text.starts_with("service") {
        Some(OutputKind::Service)
    } else if text.starts_with("purchase price reduction") || text.starts_with("entgeltminderung") {
        Some(OutputKind::PriceReduction)
    } else {
        None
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
pub(super) fn offer(written: &str) -> Option<(Offer, String)> {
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

/// The dates with an amount each, if there are several.
fn dated_amounts(written: &str) -> Option<Vec<(String, Offer, String)>> {
    let mut parts: Vec<(String, String)> = Vec::new();
    for word in written.split_whitespace() {
        let own = word.trim_end_matches([':', ',', ';']);
        if word.matches('.').count() == 2 && due(own).is_some() {
            parts.push((own.to_owned(), String::new()));
        } else if let Some((_, rest)) = parts.last_mut() {
            rest.push_str(word);
        }
    }
    if parts.len() < 2 {
        return None;
    }
    let parts = parts.into_iter().map(|(date, rest)| {
        let (offer, currency) = offer(rest.trim_matches(['/', ',', ';', '-', '–', ':']))?;
        matches!(offer, Offer::Amount(_)).then_some((date, offer, currency))
    });
    parts.collect()
}

/// The time that a single invoice date is for: the month of an award, else
/// the quarter.
fn once(title: &str, written: &str) -> Once {
    let due = due(written);
    let months = if title.to_lowercase().contains("award") {
        1
    } else {
        3
    };
    let own = due
        .and_then(date)
        .map(|(year, month, _)| (year, month.div_ceil(months) * months));
    Once {
        date: written.to_owned(),
        due,
        from: own.and_then(|(year, last)| day(year, last + 1 - months, 1)),
        until: own.and_then(|(year, last)| last_day(year, last)),
    }
}

/// The description, if the amount depends on another figure in it.
fn limit(rows: &Rows, total: &Offer) -> Option<String> {
    let text = rows.value(Field::Description);
    let has_if = |word: &str| IF.contains(&word.to_lowercase().as_str());
    let is_other = |word: &str| {
        let word = word.trim_end_matches(['.', ',', ';']);
        has_figures(word) && amount(word).map(Offer::Amount).as_ref() != Some(total)
    };
    let mut words = text.split_whitespace();
    let has_both = words.clone().any(has_if) && words.any(is_other);
    has_both.then_some(text)
}

/// Reads the table. The contract has no conditions yet.
fn read_title(lines: &[&ContractLine]) -> Result<(Rows, Contract), ContractError> {
    let rows = Rows::read(lines)?;
    if rows.words().any(|(_, line)| line.contains('\u{FFFD}')) {
        return Err(ContractError::Letters);
    }
    if rows.value(Field::Title).is_empty() {
        return Err(ContractError::OtherLayout("Title"));
    }
    let number = lines.first().and_then(|line| heading(line));
    let mut to_read = Vec::new();
    for (field, line) in rows.words() {
        let is_open = match field {
            Some(Field::Comments) => {
                let own = rows.value(Field::Comments).to_lowercase();
                !["none", "-", "n/a", "na", "no", "keine", "nein"].contains(&own.as_str())
            }
            Some(_) => false,
            None => true,
        };
        if is_open {
            to_read.push(line);
        }
    }
    let contract = Contract {
        part: 1,
        supplier: supplier(lines),
        from: None,
        until: None,
        extended: false,
        supplement: Some(Supplement {
            number: number.filter(|number| !number.is_empty()),
        }),
        terms: Vec::new(),
        to_read,
        columns: Vec::new(),
    };
    Ok((rows, contract))
}

/// Reads the agreement that starts with its heading; `None` if its conditions
/// are in an annex.
pub(super) fn read(lines: &[&ContractLine]) -> Result<Option<Contract>, ContractError> {
    let (rows, mut contract) = read_title(lines)?;
    if rows.has_annex() {
        return Ok(None);
    }
    let name = rows.value(Field::Title);
    let total = offer(&rows.value(Field::Amount));
    let (total, currency) = total.ok_or(ContractError::OtherLayout("Net Invoice Amount"))?;
    let kind = rows.kind();
    let limit = limit(&rows, &total);
    let written = rows.value(Field::Date);
    let parts = match dated_amounts(&written) {
        Some(parts) => periods(parts),
        None => vec![(once(&name, &written), total.clone(), currency)],
    };
    let sum = parts.iter().map(|(_, offer, _)| match offer {
        Offer::Amount(amount) => *amount,
        _ => rust_decimal::Decimal::ZERO,
    });
    let sum = sum.sum();
    let says_total = |line: &str| {
        let same = |word: &str| {
            let word = word.trim_end_matches(['.', ',', ';']);
            values::amount(word).map(Offer::Amount).as_ref() == Some(&total)
        };
        line.split_whitespace().any(same)
    };
    let mut to_read = Vec::new();
    for (field, line) in rows.words() {
        let is_open = match field {
            // The description repeats the amount.
            Some(Field::Description) => limit.is_none() && has_figures(&line) && !says_total(&line),
            Some(Field::Invoicing) => kind.is_none(),
            // Nobody knows how much belongs to which date.
            Some(Field::Date) => parts.len() == 1 && dates(&line).len() > 1,
            _ => false,
        };
        if is_open {
            to_read.push(line);
        }
    }
    if let Offer::Amount(total) = &total
        && parts.len() > 1
        && *total != sum
    {
        to_read.push(format!(
            "The amounts of the invoice dates add up to {}, not to {}.",
            amount_text(sum),
            amount_text(*total)
        ));
    }
    to_read.append(&mut contract.to_read);
    contract.to_read = to_read;
    contract.from = parts.first().and_then(|(once, ..)| once.from);
    contract.until = parts.last().and_then(|(once, ..)| once.until);
    let words: Vec<String> = rows.words().map(|(_, line)| line).collect();
    let parts = parts.into_iter().map(|(once, offer, currency)| {
        let month = once.due.and_then(date).map(|(_, month, _)| month);
        ContractTerm {
            name: name.clone(),
            range: None,
            offer,
            currency,
            invoicing: Some(Invoicing::OneOff(month.map(|month| month.div_ceil(3)))),
            kind,
            interpolated: false,
            own_period: false,
            words: words.clone(),
            columns: TermColumns::default(),
            once: Some(once),
            limit: limit.clone(),
        }
    });
    contract.terms = parts.collect();
    Ok(Some(contract))
}

/// Lets the times of several dates follow each other, from the first of
/// January on.
fn periods(parts: Vec<(String, Offer, String)>) -> Vec<(Once, Offer, String)> {
    let mut last: Option<u32> = None;
    let parts = parts.into_iter();
    parts
        .map(|(written, offer, currency)| {
            let due = due(&written);
            let year = due.and_then(date).map(|(year, ..)| year);
            let from = match last {
                Some(last) => Some(last + 1),
                None => year.and_then(|year| day(year, 1, 1)),
            };
            last = due;
            let once = Once {
                date: written,
                due,
                from: from.filter(|from| Some(*from) <= due),
                until: due,
            };
            (once, offer, currency)
        })
        .collect()
}

/// Reads the title page of an agreement whose conditions are in an annex.
pub(super) fn read_cover(lines: &[&ContractLine]) -> Result<Contract, ContractError> {
    let (rows, mut contract) = read_title(lines)?;
    let words: Vec<String> = [Field::Title, Field::Description, Field::Date]
        .map(|field| rows.value(field))
        .into();
    let mut days = dates(&words.join(" ")).into_iter();
    contract.from = days.next();
    contract.until = days.next();
    let is_open = |(field, line): &(Option<Field>, String)| {
        *field == Some(Field::Description) && has_figures(line)
    };
    contract
        .to_read
        .extend(rows.words().filter(is_open).map(|(_, line)| line));
    Ok(contract)
}

/// True if an agreement's conditions are in an annex.
pub(super) fn has_annex(lines: &[&ContractLine]) -> bool {
    Rows::read(lines).is_ok_and(|rows| rows.has_annex())
}
