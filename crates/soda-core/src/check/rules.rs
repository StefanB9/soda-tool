//! The rules for single conditions.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rust_decimal::Decimal;

use super::{
    CONDITIONS, Cause, CheckSheets, Elsewhere, ErrorReason, Finding, Place,
    conditions::{Columns, Condition, is_zero, number},
};
use crate::{
    address::column_letters,
    entered::Entered,
    error::CoreError,
    layout::{Grid, HEADER_ROWS, Value, quarter_header, text},
    quarter::Quarter,
    same_amount,
    snapshot::{FigureName, unique},
};

/// A supplier and a description, as the workbook matches them: without
/// regard to capitals.
pub(crate) type FigureKey = (String, String);

/// A row with figures.
struct FigureRow {
    row: u32,
    supplier: String,
    description: String,
    quarters: [Option<Decimal>; 4],
    /// The quarters with a figure, even if it is 0.
    entered: [bool; 4],
}

impl FigureRow {
    /// The sum of its quarters.
    fn total(&self) -> Decimal {
        self.quarters.iter().flatten().sum()
    }
}

/// What the rules look up in other sheets.
pub(super) struct Lookup<'a, G> {
    figures: &'a G,
    rows: HashMap<FigureKey, Vec<FigureRow>>,
    base: HashSet<String>,
    estimates: HashSet<String>,
}

pub(crate) fn figure_key(supplier: &str, description: &str) -> FigureKey {
    (supplier.to_lowercase(), description.to_lowercase())
}

impl<'a, G: Grid> Lookup<'a, G> {
    pub(super) fn new(sheets: &CheckSheets<'a, G>) -> Result<Self, CoreError> {
        let figures = sheets.figures;
        let (head, first) = quarter_header(figures)?;
        let entered = Entered::read(figures)?;
        let (last_row, last_column) = figures.size();
        let find = |header: &str, name| {
            (1..=last_column)
                .find(|&column| text(figures, head, column).eq_ignore_ascii_case(header))
                .ok_or(CoreError::MissingHeader(name))
        };
        let supplier = find("Supplier", "column \"Supplier\"")?;
        let description = find("Description", "column \"Description\"")?;
        let mut rows: HashMap<_, Vec<_>> = HashMap::new();
        for row in head + 1..=last_row {
            let name = text(figures, row, supplier);
            if name.is_empty() {
                continue;
            }
            let description = text(figures, row, description);
            rows.entry(figure_key(&name, &description))
                .or_default()
                .push(FigureRow {
                    row,
                    supplier: name,
                    description,
                    quarters: [0, 1, 2, 3]
                        .map(|quarter| number(&figures.content(row, first + quarter).value)),
                    entered: entered.quarters(row),
                });
        }
        Ok(Self {
            figures,
            rows,
            base: keys(sheets.base)?,
            estimates: keys(sheets.estimates)?,
        })
    }

    /// The figures of every row, to compare them with another copy.
    pub(super) fn snapshot(&self) -> BTreeMap<FigureName, [Option<Decimal>; 4]> {
        let mut rows: Vec<&FigureRow> = self.rows.values().flatten().collect();
        rows.sort_by_key(|row| row.row);
        unique(
            rows.into_iter().map(|row| {
                let name = FigureName {
                    supplier: row.supplier.clone(),
                    description: row.description.clone(),
                };
                (name, row.quarters)
            }),
            |name, number| FigureName {
                supplier: name.supplier.clone(),
                description: format!("{} ({number})", name.description),
            },
        )
    }

    /// The quarters up to `last` that a condition has no figure for, although
    /// it has a row; all four if no quarter is set.
    fn not_entered(&self, condition: &Condition, last: Option<Quarter>) -> Vec<String> {
        let rows = self.rows_of(condition);
        (1..=last.map_or(4, Quarter::number))
            .filter(|quarter| {
                rows.iter().any(|row| {
                    let entered = row.entered.get(usize::from(*quarter) - 1);
                    entered == Some(&false)
                })
            })
            .map(|quarter| format!("Q{quarter}"))
            .collect()
    }

    fn rows_of(&self, condition: &Condition) -> &[FigureRow] {
        self.rows
            .get(&figure_key(&condition.supplier, &condition.identifier))
            .map_or(&[], Vec::as_slice)
    }

    /// Why a condition shows an error.
    fn reason(&self, condition: &Condition) -> ErrorReason {
        if condition.source.is_empty() {
            return if !self.base.contains(&condition.key) {
                ErrorReason::NotInBase
            } else if !self.estimates.contains(&condition.key) {
                ErrorReason::NotInEstimates
            } else {
                ErrorReason::Unknown
            };
        }
        let (_, last_column) = self.figures.size();
        self.rows_of(condition)
            .iter()
            .map(|found| found.row)
            .find(|&row| {
                (1..=last_column).any(|column| {
                    matches!(self.figures.content(row, column).value, Value::Error(_))
                })
            })
            .map_or(ErrorReason::Unknown, ErrorReason::Figures)
    }
}

/// The header of the column that the conditions look their supplier up in.
pub(crate) fn key_header(grid: &impl Grid) -> Result<(u32, u32), CoreError> {
    let (last_row, last_column) = grid.size();
    (1..=last_row.min(HEADER_ROWS))
        .flat_map(|row| (1..=last_column).map(move |column| (row, column)))
        .find(|&(row, column)| text(grid, row, column).starts_with("Match Supplier & Contractor"))
        .ok_or(CoreError::MissingHeader(
            "column \"Match Supplier & Contractor\"",
        ))
}

/// The entries of that column.
fn keys(grid: &impl Grid) -> Result<HashSet<String>, CoreError> {
    let (last_row, _) = grid.size();
    let (head, column) = key_header(grid)?;
    Ok((head + 1..=last_row)
        .map(|row| text(grid, row, column).to_lowercase())
        .collect())
}

/// Collects findings; the same cause is one finding.
#[derive(Default)]
pub(super) struct Findings {
    list: Vec<Finding>,
    /// Positions in the list by key.
    known: HashMap<String, usize>,
}

impl Findings {
    pub(super) fn add(
        &mut self,
        cause: Cause,
        member: String,
        place: Place,
        effect: Option<Decimal>,
    ) {
        let new = Finding {
            cause,
            members: BTreeSet::new(),
            places: Vec::new(),
            effect: None,
        };
        let next = self.list.len();
        let index = *self.known.entry(new.key()).or_insert(next);
        if index == next {
            self.list.push(new);
        }
        if let Some(finding) = self.list.get_mut(index) {
            finding.places.push(Place {
                member: member.clone(),
                effect,
                ..place
            });
            finding.members.insert(member);
            if let Some(effect) = effect {
                *finding.effect.get_or_insert_default() += effect;
            }
        }
    }

    pub(super) fn into_list(self) -> Vec<Finding> {
        self.list
    }
}

/// A place in a condition's line.
pub(super) fn place(condition: &Condition, column: u32, shows: String) -> Place {
    Place {
        sheet: CONDITIONS.to_owned(),
        cell: format!("{}{}", column_letters(column), condition.row),
        about: condition.about(),
        shows,
        ..Place::default()
    }
}

/// Finds conditions without figures; `quarter` is the one the conditions are
/// set to. A figure of 0 was checked, an empty cell was not.
pub(super) fn without_figures<G: Grid>(
    conditions: &[Condition],
    columns: &Columns,
    lookup: &Lookup<'_, G>,
    quarter: Option<Quarter>,
    findings: &mut Findings,
) {
    let used: HashSet<FigureKey> = conditions
        .iter()
        .filter(|condition| !condition.source.is_empty())
        .map(|condition| figure_key(&condition.supplier, &condition.identifier))
        .collect();
    // The rows no condition uses, by description.
    let mut unused: HashMap<&str, Vec<&FigureRow>> = HashMap::new();
    for (key, rows) in &lookup.rows {
        if !used.contains(key) {
            unused.entry(&key.1).or_default().extend(rows);
        }
    }
    for condition in conditions.iter().filter(|condition| condition.active) {
        // A fixed amount has a value without figures.
        if !is_zero(&condition.base) || !is_zero(&condition.value) {
            continue;
        }
        let shows = |text| place(condition, columns.base, text);
        if condition.source.is_empty() {
            let shows = shows("0".to_owned());
            findings.add(Cause::NoBase, condition.member(), shows, None);
            continue;
        }
        if !lookup.rows_of(condition).is_empty() {
            let empty = lookup.not_entered(condition, quarter);
            if !empty.is_empty() {
                let shows = shows(format!("0, nothing entered for {}", empty.join(", ")));
                findings.add(Cause::NoBase, condition.member(), shows, None);
            }
            continue;
        }
        let shows = shows("0".to_owned());
        let row = match unused
            .get(condition.identifier.to_lowercase().as_str())
            .map(Vec::as_slice)
        {
            Some([row]) => Some(*row),
            _ => None,
        };
        let effect = row.and_then(|row| Some(row.total() * condition.percent? / condition.rate?));
        let cause = Cause::NoRow {
            supplier: condition.supplier.clone(),
            identifier: condition.identifier.clone(),
            elsewhere: row.map(|row| Elsewhere {
                row: row.row,
                supplier: row.supplier.clone(),
            }),
        };
        findings.add(cause, condition.member(), shows, effect);
    }
}

/// Repeats the workbook's own checks where they are more than rounding.
/// Returns the rows whose missing country is explained by them.
pub(super) fn own_checks<G: Grid>(
    grid: &G,
    conditions: &[Condition],
    columns: &Columns,
    findings: &mut Findings,
) -> HashSet<u32> {
    let mut explained = HashSet::new();
    for condition in conditions {
        let says =
            |column, word: &str| text(grid, condition.row, column).eq_ignore_ascii_case(word);
        if condition.service
            && says(columns.service_check, "check")
            && !same_amount(condition.net, condition.open)
        {
            let country = grid.content(condition.row, columns.country).value;
            let no_country = matches!(country, Value::Error(_));
            if no_country {
                explained.insert(condition.row);
            }
            let difference = (condition.net - condition.open).abs();
            findings.add(
                Cause::Service {
                    supplier: condition.supplier.clone(),
                    no_country,
                },
                condition.member(),
                place(
                    condition,
                    columns.service_check,
                    format!(
                        "net {}, to be invoiced {}",
                        condition.net.round_dp(2).normalize(),
                        condition.open.round_dp(2).normalize()
                    ),
                ),
                condition.rate.map(|rate| difference / rate),
            );
        }
        if says(columns.status_check, "check") {
            findings.add(
                Cause::Status,
                condition.member(),
                place(condition, columns.status_check, condition.status()),
                None,
            );
        }
        if says(columns.marker_check, "check") {
            findings.add(
                Cause::Marker,
                condition.member(),
                place(condition, columns.marker_check, "check".to_owned()),
                None,
            );
        }
    }
    explained
}

/// Finds conditions that show an error; `errors` are their columns with the
/// error, by row.
pub(super) fn with_errors<G: Grid>(
    conditions: &[Condition],
    columns: &Columns,
    lookup: &Lookup<'_, G>,
    errors: &BTreeMap<u32, Vec<(u32, String)>>,
    explained: &HashSet<u32>,
    findings: &mut Findings,
) {
    for condition in conditions.iter().filter(|condition| condition.active) {
        let Some(errors) = errors.get(&condition.row) else {
            continue;
        };
        let other = errors.iter().find(|(column, _)| *column != columns.country);
        let ((column, text), reason) = match (other, errors.first()) {
            (Some(error), _) => (error, lookup.reason(condition)),
            (None, Some(error)) if !explained.contains(&condition.row) => {
                (error, ErrorReason::NoCountry)
            }
            _ => continue,
        };
        let more = match errors.len() - 1 {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        findings.add(
            Cause::Error {
                supplier: condition.supplier.clone(),
                reason,
            },
            condition.member(),
            place(condition, *column, format!("{text}{more}")),
            None,
        );
    }
}
