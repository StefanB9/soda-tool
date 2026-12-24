//! Reads the terms of the conditions.

use std::collections::{BTreeSet, HashMap};

use rust_decimal::{Decimal, prelude::ToPrimitive};

use super::{
    Calculated, Invoicing, Level, Problem, Results, Step, Taken, Terms, Unit,
    volumes::{Lookup, Volumes},
};
use crate::{
    check::{EXCEL_TO_1970, head_row, header, is_active, is_condition, number},
    error::CoreError,
    layout::{Formula, Grid, Value, text},
    quarter::Quarter,
};

/// The most levels a condition can have.
const LEVELS: usize = 10;

/// The headers of the text columns that decide how a condition is calculated.
const INVOICING: &str = "Invoicing";
const LEVELS_IN: &str = "Levels in € / %";
const INTERPOLATION: &str = "Interpolation";
const INCREMENTAL: &str = "Incremental bonus";
const DISCOUNT_IN: &str = "Discount in € / %";

/// The columns of the conditions sheet.
struct Columns {
    id: u32,
    supplier: u32,
    key: u32,
    currency: u32,
    description: u32,
    invoicing: u32,
    signed: u32,
    agreement: u32,
    excluded: u32,
    source: u32,
    identifier: u32,
    levels_in: u32,
    interpolation: u32,
    incremental: u32,
    agreed: u32,
    /// Where the levels start, with their discounts.
    levels: Vec<(u32, u32)>,
    discount_in: u32,
    date: u32,
    estimate: u32,
    base: u32,
    growth: u32,
    level: u32,
    percent: u32,
    value: u32,
    quarters: [u32; 4],
}

impl Columns {
    fn find(grid: &impl Grid, head: u32) -> Result<Self, CoreError> {
        let (_, last_column) = grid.size();
        let mut headers: HashMap<String, u32> = HashMap::new();
        for column in 1..=last_column {
            headers.entry(header(grid, head, column)).or_insert(column);
        }
        let named = |name: &str| {
            let column = headers.get(name).copied();
            column.ok_or_else(|| CoreError::NoColumn(name.to_owned()))
        };
        // The latest year's column of a header that ends with a year.
        let latest = |start: &str| {
            headers
                .iter()
                .filter_map(|(header, column)| {
                    let year: u16 = header.strip_prefix(start)?.trim().parse().ok()?;
                    Some((year, *column))
                })
                .max()
                .map(|(_, column)| column)
                .ok_or_else(|| CoreError::NoColumn(format!("{start} with a year")))
        };
        let levels: Vec<(u32, u32)> = (1..=LEVELS)
            .map_while(|level| {
                let from = headers.get(&format!("Growth level {level}"))?;
                let discount = headers.get(&format!("Discount level {level}"))?;
                Some((*from, *discount))
            })
            .collect();
        if levels.is_empty() {
            return Err(CoreError::NoColumn("Growth level 1".to_owned()));
        }
        Ok(Self {
            id: named("Condition ID")?,
            supplier: named("Supplier (manual)")?,
            key: named("Marker Supplier (manual)")?,
            currency: named("Currency (manual)")?,
            description: named("Description (on JV)")?,
            invoicing: named(INVOICING)?,
            signed: named("JV SIGNED")?,
            agreement: named("status of agreement (categorisation)")?,
            excluded: named("Condition to be not considered")?,
            source: named("Match Manual Entries")?,
            identifier: named("Identifier (for match only)")?,
            levels_in: named(LEVELS_IN)?,
            interpolation: named(INTERPOLATION)?,
            incremental: named(INCREMENTAL)?,
            agreed: latest("Agreed Base")?,
            levels,
            discount_in: named(DISCOUNT_IN)?,
            date: named("Condition date (one-off)")?,
            estimate: named("PV YE est. (curr.)")?,
            base: latest("Base")?,
            growth: named("% Growth of PV")?,
            level: named("Reached Level")?,
            percent: named("reached Level in %")?,
            value: named("value considered (€)")?,
            quarters: [
                named("To be invoiced Q1 (curr.)")?,
                named("To be invoiced Q2 (curr.)")?,
                named("To be invoiced Q3 (curr.)")?,
                named("To be invoiced Q4 (curr.)")?,
            ],
        })
    }
}

/// What a column shows that the app does not understand.
fn unclear(column: &str, value: Value) -> Problem {
    Problem::Unclear {
        column: column.to_owned(),
        shows: match value {
            Value::Empty => String::new(),
            Value::Number(number) => number.normalize().to_string(),
            Value::Text(text) | Value::Error(text) => text,
            Value::Other => "TRUE/FALSE".to_owned(),
        },
    }
}

/// A line of the conditions sheet.
struct Line<'a, G> {
    grid: &'a G,
    row: u32,
    columns: &'a Columns,
}

impl<G: Grid> Line<'_, G> {
    fn text(&self, column: u32) -> String {
        text(self.grid, self.row, column)
    }

    fn number(&self, column: u32) -> Option<Decimal> {
        number(&self.grid.content(self.row, column).value)
    }

    /// One of several words.
    fn choice<T: Copy>(
        &self,
        name: &str,
        column: u32,
        choices: &[(&str, T)],
    ) -> Result<T, Problem> {
        let shows = self.text(column);
        choices
            .iter()
            .find(|(word, _)| *word == shows)
            .map(|(_, choice)| *choice)
            .ok_or_else(|| unclear(name, self.grid.content(self.row, column).value))
    }

    /// The levels up to the first empty one.
    fn levels(&self, taken: &mut BTreeSet<Taken>) -> Result<Vec<Level>, Problem> {
        let mut levels = Vec::with_capacity(self.columns.levels.len());
        for (index, &(from, discount)) in (1..).zip(&self.columns.levels) {
            let mut read = |name, column, kind| {
                let content = self.grid.content(self.row, column);
                let found = match content.value {
                    Value::Number(number) => Some(number),
                    Value::Empty => None,
                    Value::Text(text) if text.trim().is_empty() => None,
                    other => return Err(unclear(&format!("{name} level {index}"), other)),
                };
                if found.is_some() && content.formula.is_some() {
                    taken.insert(kind);
                }
                Ok(found)
            };
            let Some(from) = read("Growth", from, Taken::Levels)? else {
                break;
            };
            // Excel counts an empty discount as 0.
            let discount = read("Discount", discount, Taken::Discounts)?.unwrap_or_default();
            levels.push(Level { from, discount });
        }
        Ok(levels)
    }

    /// The growth, if its cell only names a cell of another sheet.
    fn growth_from_elsewhere(&self) -> Option<Decimal> {
        let content = self.grid.content(self.row, self.columns.growth);
        match content.formula {
            Some(Formula::Own(formula)) if formula.contains('!') && !formula.contains('(') => {
                number(&content.value)
            }
            _ => None,
        }
    }

    fn invoicing(&self) -> Result<Invoicing, Problem> {
        let date = self.number(self.columns.date).and_then(|serial| {
            let day = serial.to_u32()?.checked_sub(EXCEL_TO_1970)?;
            Some(Quarter::of_day(day)?.number())
        });
        self.choice(
            INVOICING,
            self.columns.invoicing,
            &[
                ("quarterly", Invoicing::Quarterly),
                ("bi-annually", Invoicing::BiAnnually),
                ("annually", Invoicing::Annually),
                ("one-off", Invoicing::OneOff(date)),
            ],
        )
    }

    fn terms(&self, lookup: &Lookup, taken: &mut BTreeSet<Taken>) -> Result<Terms, Problem> {
        let columns = self.columns;
        let units = [("in €", Unit::Amount), ("in %", Unit::Percent)];
        let answers = [("yes", true), ("no", false)];
        let volumes: Volumes = if self.text(columns.source).is_empty() {
            let found = lookup.supplier(&self.text(columns.key));
            found.ok_or(Problem::NoVolumes)?
        } else {
            lookup.figures(&self.text(columns.supplier), &self.text(columns.identifier))
        };
        let invoicing = self.invoicing()?;
        let levels_in = self.choice(LEVELS_IN, columns.levels_in, &units)?;
        let discount_in = self.choice(DISCOUNT_IN, columns.discount_in, &units)?;
        let agreed = self.number(columns.agreed);
        let growth = match levels_in {
            Unit::Percent => self.growth_from_elsewhere(),
            Unit::Amount => None,
        };
        if growth.is_some() {
            taken.insert(Taken::Growth);
        }
        // An error matters only where the volume is used.
        let volume = |volume: Option<Decimal>, used: bool| match volume {
            None if used => Err(Problem::VolumeError),
            other => Ok(other.unwrap_or_default()),
        };
        let by_quarter = discount_in == Unit::Percent
            && matches!(invoicing, Invoicing::Quarterly | Invoicing::BiAnnually);
        let by_growth = levels_in == Unit::Percent && growth.is_none() && agreed.is_none();
        let [first, second, third, fourth] = volumes.quarters;
        Ok(Terms {
            estimate: volume(volumes.estimate, true)?,
            volumes: [
                volume(first, by_quarter)?,
                volume(second, by_quarter)?,
                volume(third, by_quarter)?,
                volume(fourth, by_quarter)?,
            ],
            last_year: volume(volumes.last_year, by_growth)?,
            agreed,
            incremental: self.choice(INCREMENTAL, columns.incremental, &answers)?,
            growth,
            levels_in,
            levels: self.levels(taken)?,
            discount_in,
            interpolated: self.choice(INTERPOLATION, columns.interpolation, &answers)?,
            invoicing,
            signed: self.text(columns.signed) == "yes",
        })
    }

    /// The results the workbook shows.
    fn excel(&self) -> Results {
        let columns = self.columns;
        Results {
            estimate: self.number(columns.estimate),
            base: self.number(columns.base),
            growth: self.number(columns.growth),
            level: self.number(columns.level),
            percent: self.number(columns.percent),
            value: self.number(columns.value),
            quarters: columns.quarters.map(|column| self.number(column)),
        }
    }

    /// The steps whose cells hold a number instead of a formula.
    fn typed(&self) -> BTreeSet<Step> {
        let columns = self.columns;
        [
            (Step::Estimate, columns.estimate),
            (Step::Base, columns.base),
            (Step::Growth, columns.growth),
            (Step::Level, columns.level),
            (Step::Percent, columns.percent),
            (Step::Value, columns.value),
        ]
        .into_iter()
        .filter(|&(_, column)| {
            let content = self.grid.content(self.row, column);
            content.formula.is_none() && number(&content.value).is_some()
        })
        .map(|(step, _)| step)
        .collect()
    }

    fn calculated(&self, lookup: &Lookup) -> Option<Calculated> {
        let columns = self.columns;
        let id = self.text(columns.id);
        let supplier = self.text(columns.supplier);
        if !is_condition(&id, &supplier)
            || !is_active(&self.text(columns.agreement), &self.text(columns.excluded))
        {
            return None;
        }
        let currency = self.text(columns.currency);
        let rate = lookup.rate(&currency);
        let mut taken = BTreeSet::new();
        let terms = self.terms(lookup, &mut taken);
        let app = match (&terms, rate) {
            (Err(problem), _) => Err(problem.clone()),
            (Ok(_), None) => Err(Problem::NoRate(currency.clone())),
            (Ok(terms), Some(rate)) => Ok(results(terms, rate)),
        };
        Some(Calculated {
            row: self.row,
            id,
            supplier,
            description: self.text(columns.description),
            currency,
            rate,
            terms: terms.ok(),
            app,
            excel: self.excel(),
            taken,
            typed: self.typed(),
        })
    }
}

/// The app's results, in the form Excel shows them.
fn results(terms: &Terms, rate: Decimal) -> Results {
    let worth = terms.worth();
    Results {
        estimate: Some(terms.estimate),
        base: Some(worth.base),
        growth: worth.growth,
        level: worth.level.map(Decimal::from),
        percent: worth.percent,
        value: worth.value.checked_div(rate),
        quarters: worth.quarters.map(Some),
    }
}

/// Reads and calculates every condition that counts.
pub(super) fn conditions<G: Grid>(grid: &G, lookup: &Lookup) -> Result<Vec<Calculated>, CoreError> {
    let head = head_row(grid)?;
    let columns = Columns::find(grid, head)?;
    Ok((head + 1..=grid.size().0)
        .filter_map(|row| {
            let columns = &columns;
            Line { grid, row, columns }.calculated(lookup)
        })
        .collect())
}
