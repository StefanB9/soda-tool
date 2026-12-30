//! Checks a draft and turns it into cells.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Display, Formatter},
};

use rust_decimal::Decimal;
use thiserror::Error;

use super::{EntryBook, EntryCell, EntryDraft, EntryField, Numbers, numbers::split};
use crate::{
    calculate::{Level, Unit},
    calendar::date,
    contract::{Offer, amount, dates, same_name, share},
};

/// Discounts above this are unusual.
const HIGH: Decimal = Decimal::from_parts(5, 0, 0, false, 2);

/// Why a draft cannot be written.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EntryProblem {
    /// A field is empty.
    #[error("{} is missing.", .0.name())]
    Missing(EntryField),
    /// A field has something else than expected.
    #[error("{} cannot be read.", .0.name())]
    Unreadable(EntryField),
    /// The number is not free.
    #[error("{0} is already used.")]
    Used(String),
    /// Another condition cannot take over a number with invoices.
    #[error(
        "{0} was already invoiced this year, so only a condition with exactly the same name can \
         keep it. Take a new number."
    )]
    InvoicedNumber(String),
    /// A row of the workbook gets other changes too.
    #[error("{0} already gets other changes on this list. Remove those first.")]
    Listed(String),
    /// The kind changes, and nobody knows whether something was invoiced.
    #[error(
        "It changes between price reduction and service. Load the SAP postings first: if {0} was \
         invoiced this year, its comment has to say so."
    )]
    UnknownInvoices(String),
    /// The number does not fit to whether it is signed.
    #[error("Drafts have a Temp number, signed conditions have none.")]
    DraftNumber,
    /// The levels are not in order.
    #[error("The levels must start with the lowest.")]
    LevelOrder,
    /// There are more levels than columns.
    #[error("The workbook has room for {0} levels.")]
    TooManyLevels(usize),
    /// The last day is before the first.
    #[error("The period ends before it starts.")]
    PeriodOrder,
    /// A cell would replace a formula.
    #[error("Column {} is calculated by the template row.", column_name(*.0))]
    Formula(u32),
}

/// Something about a draft that the user should look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryHint {
    /// A discount is higher than most.
    HighDiscount(Decimal),
    /// The manual figures have no line with this description.
    NewFigures(String),
    /// A row has the same name.
    SameName(String),
    /// The condition takes over this number and overwrites its row.
    TakesOver(String, u32),
    /// The replaced condition is already invoiced in the workbook's year.
    Invoiced(String),
    /// The period is not in the workbook's year.
    OtherYear(u16),
    /// SAP has postings for a row that gets new terms.
    NewTerms(String),
    /// Formulas in these cells use a row that should be deleted.
    RowInUse(u32, Vec<String>),
    /// Only a row that is deleted has these texts below their headers.
    OnlyInOldRow(u32, Vec<(String, String)>),
}

impl Display for EntryHint {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::HighDiscount(discount) => {
                write!(f, "{} is unusually high.", Offer::Share(*discount))
            }
            Self::NewFigures(line) => write!(
                f,
                "Manual Entries has no line \"{line}\" for this supplier, so the file gets one."
            ),
            Self::SameName(id) => write!(
                f,
                "{id} has the same name. If only its terms changed, give this one its number."
            ),
            Self::TakesOver(id, row) => write!(
                f,
                "{id} stays: the new terms overwrite row {row}, and no row is added."
            ),
            Self::Invoiced(id) => write!(
                f,
                "SAP has postings of this year for {id}. Once cancelled, it counts for no quarter \
                 of the year."
            ),
            Self::OtherYear(year) => {
                write!(f, "The period is outside the workbook's year {year}.")
            }
            Self::NewTerms(id) => write!(
                f,
                "SAP has postings of this year for {id}. The new terms count for the whole year."
            ),
            Self::RowInUse(row, cells) => write!(
                f,
                "Formulas in {} use row {row}, so it must not be deleted before they are changed.",
                cells.join(", ")
            ),
            Self::OnlyInOldRow(row, cells) => {
                let cells: Vec<String> = cells
                    .iter()
                    .map(|(header, text)| format!("{header} \"{text}\""))
                    .collect();
                write!(
                    f,
                    "Only row {row} has: {}. Copy it if you still need it, because the row is \
                     deleted.",
                    cells.join(", ")
                )
            }
        }
    }
}

/// What was found in a draft.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntryCheck {
    /// What keeps it from being written.
    pub problems: Vec<EntryProblem>,
    /// What the user should look at.
    pub hints: Vec<EntryHint>,
}

/// A column's letters, such as "AB".
pub(super) fn column_name(mut column: u32) -> String {
    let mut letters = Vec::new();
    while let Some(rest) = column.checked_sub(1) {
        letters.push(char::from(
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZ"[(rest % 26) as usize],
        ));
        column = rest / 26;
    }
    letters.iter().rev().collect()
}

/// Reads "3%", "80,000" or "from 10%: 3%, from 20%: 4%".
pub(super) fn parse_offer(text: &str) -> Option<Offer> {
    let text = text.trim();
    let Some(levels) = text.strip_prefix("from ") else {
        return share(text)
            .map(Offer::Share)
            .or_else(|| amount(text).map(Offer::Amount));
    };
    let mut unit = None;
    let levels = levels
        .split("from ")
        .map(|level| {
            let (from, discount) = level.split_once(':')?;
            let (from, own) = match share(from) {
                Some(from) => (from, Unit::Percent),
                None => (amount(from)?, Unit::Amount),
            };
            if unit.replace(own).is_some_and(|before| before != own) {
                return None;
            }
            let discount = share(discount.trim().trim_end_matches(','))?;
            Some(Level { from, discount })
        })
        .collect::<Option<Vec<_>>>()?;
    let levels_in = unit?;
    Some(Offer::Levels { levels_in, levels })
}

fn read_day(text: &str) -> Option<u32> {
    match dates(text).as_slice() {
        [day] => Some(*day),
        _ => None,
    }
}

type Cells = Vec<(u32, EntryCell)>;

impl EntryBook {
    /// The cells of a field; `day` is when it is written. Cells that the
    /// answer leaves empty are named too, because an existing row can have
    /// something there.
    pub(super) fn cells_of(
        &self,
        field: EntryField,
        text: &str,
        day: u32,
    ) -> Result<Cells, EntryProblem> {
        let unreadable = EntryProblem::Unreadable(field);
        let words = |known: &[&str]| {
            let word = EntryCell::Text(text.to_owned());
            known.contains(&text).then_some(word)
        };
        let any = || Some(EntryCell::Text(text.to_owned()));
        let number = |digits: usize| {
            let is_number = text.bytes().all(|byte| byte.is_ascii_digit()) && text.len() >= digits;
            text.parse()
                .ok()
                .filter(|_| is_number)
                .map(EntryCell::Number)
        };
        let columns = &self.columns;
        let cell = match field {
            EntryField::Grants => return self.offer_cells(text),
            EntryField::Signed => {
                let word = |word: &str| EntryCell::Text(word.to_owned());
                let (agreed, agreement, excluded, comment) = match text {
                    "yes" => ("agreed", "certain", EntryCell::Empty, EntryCell::Empty),
                    "no" => (
                        "draft",
                        "probable",
                        EntryCell::Day(day),
                        word("Not Signed Yet"),
                    ),
                    _ => return Err(unreadable),
                };
                let own = columns
                    .plain
                    .get(&field)
                    .map(|column| (*column, word(text)));
                return Ok(own
                    .into_iter()
                    .chain([
                        (columns.agreed, word(agreed)),
                        (columns.agreement, word(agreement)),
                        (columns.excluded, excluded),
                        (columns.comment, comment),
                    ])
                    .collect());
            }
            // The replaced row is changed, not this one.
            EntryField::Replaces => return Ok(Vec::new()),
            EntryField::Number => split(text)
                .filter(|(prefix, _)| ["BON", "WKZ", "Temp"].contains(prefix))
                .filter(|_| {
                    text.split_once('-')
                        .is_some_and(|(_, digits)| digits.len() == 4)
                })
                .and_then(|_| any()),
            EntryField::Supplier
            | EntryField::Description
            | EntryField::Organisation
            | EntryField::Contractor
            | EntryField::Ticket => any(),
            EntryField::Source | EntryField::Identifier => {
                Some(any().filter(|_| !text.is_empty()).unwrap_or_default())
            }
            EntryField::Interpolated | EntryField::Incremental => words(&["yes", "no"]),
            EntryField::Currency => {
                let is_code = text.len() == 3 && text.bytes().all(|byte| byte.is_ascii_uppercase());
                any().filter(|_| is_code)
            }
            EntryField::Invoicing => words(&["quarterly", "bi-annually", "annually", "one-off"]),
            EntryField::Kind => words(&["Purchase Price Reduction", "Service"]),
            EntryField::Validity => {
                let year = text.strip_prefix("only ").unwrap_or_default();
                let is_year = year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit());
                any().filter(|_| is_year || text == "permanent")
            }
            EntryField::ContractYear => number(4).filter(|_| text.len() == 4),
            EntryField::SapNumber => number(1),
            EntryField::From | EntryField::Until | EntryField::Due => {
                read_day(text).map(EntryCell::Day)
            }
        };
        let cell = cell.ok_or(unreadable)?;
        let column = columns.plain.get(&field);
        Ok(column.map(|column| (*column, cell)).into_iter().collect())
    }

    fn offer_cells(&self, text: &str) -> Result<Cells, EntryProblem> {
        let columns = &self.columns;
        let offer = parse_offer(text).ok_or(EntryProblem::Unreadable(EntryField::Grants))?;
        let single = |discount| {
            let from = Decimal::ZERO;
            (Unit::Amount, vec![Level { from, discount }])
        };
        let (discount_in, (levels_in, levels)) = match offer {
            Offer::Share(share) => (Unit::Percent, single(share)),
            Offer::Amount(amount) => (Unit::Amount, single(amount)),
            Offer::Levels { levels_in, levels } => (Unit::Percent, (levels_in, levels)),
        };
        if levels.len() > columns.levels.len() {
            return Err(EntryProblem::TooManyLevels(columns.levels.len()));
        }
        if !levels.is_sorted_by(|a, b| a.from < b.from) {
            return Err(EntryProblem::LevelOrder);
        }
        let unit = |unit| {
            let word = match unit {
                Unit::Percent => "in %",
                Unit::Amount => "in €",
            };
            EntryCell::Text(word.to_owned())
        };
        let cell = |value: Option<Decimal>, unit| match (value, unit) {
            (None, _) => EntryCell::Empty,
            (Some(value), Unit::Percent) => EntryCell::Share(value),
            (Some(value), Unit::Amount) => EntryCell::Number(value),
        };
        let mut cells = vec![(columns.levels_in, unit(levels_in))];
        let mut levels = levels.into_iter();
        let mut discounts = vec![(columns.discount_in, unit(discount_in))];
        for (from, discount) in &columns.levels {
            let level = levels.next();
            cells.push((*from, cell(level.map(|level| level.from), levels_in)));
            let own = level.map(|level| level.discount);
            discounts.push((*discount, cell(own, discount_in)));
        }
        cells.append(&mut discounts);
        Ok(cells)
    }

    /// The cells of a new row, or everything that keeps it from being
    /// written.
    pub(super) fn cells(
        &self,
        draft: &EntryDraft,
        day: u32,
    ) -> Result<BTreeMap<u32, EntryCell>, Vec<EntryProblem>> {
        let mut problems = Vec::new();
        let mut cells = BTreeMap::new();
        for field in EntryField::ALL {
            let is_answer = matches!(field, EntryField::Source | EntryField::Identifier);
            let text = draft
                .get(field)
                .filter(|text| is_answer || !text.is_empty());
            let is_optional = match field {
                EntryField::Ticket | EntryField::Replaces => true,
                EntryField::Due => !draft.is(EntryField::Invoicing, "one-off"),
                // Both are answered together.
                EntryField::Identifier => draft.get(EntryField::Source).is_none_or(str::is_empty),
                _ => false,
            };
            match text {
                None if is_optional => {}
                None => problems.push(EntryProblem::Missing(field)),
                Some(text) => match self.cells_of(field, text, day) {
                    Ok(own) => cells.extend(own),
                    Err(problem) => problems.push(problem),
                },
            }
        }
        if draft
            .get(EntryField::Source)
            .is_some_and(|source| !source.is_empty())
            && draft.is(EntryField::Identifier, "")
        {
            problems.push(EntryProblem::Missing(EntryField::Identifier));
        }
        cells.retain(|_, cell| *cell != EntryCell::Empty);
        if let Some(marker) = self.marker(draft) {
            cells.insert(self.columns.marker, marker);
        }
        let formulas = cells.keys().filter(|column| self.formulas.contains(column));
        problems.extend(formulas.map(|column| EntryProblem::Formula(*column)));
        if problems.is_empty() {
            Ok(cells)
        } else {
            Err(problems)
        }
    }

    /// The mark that rows with the same figures have.
    fn marker(&self, draft: &EntryDraft) -> Option<EntryCell> {
        let fields = [EntryField::Source, EntryField::Identifier];
        let mut rows = self.rows_of(draft.get(EntryField::Supplier)?);
        let same = rows.find(|row| {
            let same = |field| draft.is(field, row.get(field));
            !row.get(EntryField::Source).is_empty() && fields.into_iter().all(same)
        })?;
        match same.values.get(&self.columns.marker)? {
            crate::layout::Value::Text(text) if !text.trim().is_empty() => {
                Some(EntryCell::Text(text.trim().to_owned()))
            }
            _ => None,
        }
    }

    /// Whether a draft can have its number. That of an existing row is meant
    /// to overwrite it.
    fn check_number(
        &self,
        draft: &EntryDraft,
        numbers: &Numbers,
        invoiced: &BTreeSet<String>,
    ) -> EntryCheck {
        let mut check = EntryCheck::default();
        let number = draft.get(EntryField::Number).unwrap_or_default();
        let id = || number.to_owned();
        let is_used = numbers.has(number);
        match self.taken_over(draft).filter(|_| !is_used) {
            Some(row) if Self::can_take_over(draft, row, invoiced) => {
                check.hints.push(EntryHint::TakesOver(id(), row.row));
                if invoiced.contains(number) {
                    check.hints.push(EntryHint::NewTerms(id()));
                }
            }
            Some(_) => check.problems.push(EntryProblem::InvoicedNumber(id())),
            None if is_used || self.row_with(number).is_some() => {
                check.problems.push(EntryProblem::Used(id()));
            }
            None => {}
        }
        check
    }

    /// Checks a draft. `numbers` are the used ones without its own and without
    /// that of the row it overwrites, and `invoiced` the conditions with
    /// postings of the workbook's year.
    pub fn check(
        &self,
        draft: &EntryDraft,
        numbers: &Numbers,
        invoiced: &BTreeSet<String>,
    ) -> EntryCheck {
        let mut problems = self.cells(draft, 0).err().unwrap_or_default();
        let mut own = self.check_number(draft, numbers, invoiced);
        problems.append(&mut own.problems);
        let mut hints = own.hints;
        let text = |field| draft.get(field).unwrap_or_default();
        let number = text(EntryField::Number);
        let is_draft = number.starts_with("Temp-");
        let is_known = !problems.contains(&EntryProblem::Unreadable(EntryField::Number));
        if !number.is_empty() && is_known && is_draft != draft.is(EntryField::Signed, "no") {
            problems.push(EntryProblem::DraftNumber);
        }
        let day = |field| read_day(text(field));
        if let (Some(from), Some(until)) = (day(EntryField::From), day(EntryField::Until)) {
            let year = |day| date(day).map(|(year, ..)| year);
            if until < from {
                problems.push(EntryProblem::PeriodOrder);
            } else if year(from) > Some(self.year) || year(until) < Some(self.year) {
                hints.push(EntryHint::OtherYear(self.year));
            }
        }
        let highest = match parse_offer(text(EntryField::Grants)) {
            Some(Offer::Share(share)) => Some(share),
            Some(Offer::Levels { levels, .. }) => levels.iter().map(|level| level.discount).max(),
            _ => None,
        };
        hints.extend(
            highest
                .filter(|share| *share > HIGH)
                .map(EntryHint::HighDiscount),
        );
        let (supplier, line) = (text(EntryField::Supplier), text(EntryField::Identifier));
        if !line.is_empty() && !self.has_figures(supplier, line) {
            hints.push(EntryHint::NewFigures(line.to_owned()));
        }
        let replaced = text(EntryField::Replaces);
        let overwrites = self.taken_over(draft).is_some();
        if overwrites && (replaced.is_empty() || replaced == number) {
            // Nothing else changes.
        } else if replaced.is_empty() {
            let name = text(EntryField::Description);
            // A draft leaves the signed rows as they are.
            let is_new_draft = draft.is(EntryField::Signed, "no");
            let mut rows = self
                .rows_of(supplier)
                .filter(|row| !is_new_draft || row.get(EntryField::Signed) == "no");
            let same = rows.find(|row| same_name(name, row.get(EntryField::Description)));
            hints.extend(
                same.map(|row| EntryHint::SameName(row.get(EntryField::Number).to_owned())),
            );
        } else if self.row_with(replaced).is_none() {
            problems.push(EntryProblem::Unreadable(EntryField::Replaces));
        } else if invoiced.contains(replaced) {
            hints.push(EntryHint::Invoiced(replaced.to_owned()));
        }
        EntryCheck { problems, hints }
    }

    pub(super) fn has_figures(&self, supplier: &str, line: &str) -> bool {
        let line = (supplier.to_owned(), line.to_owned());
        self.figures.lines.contains(&line)
    }
}
