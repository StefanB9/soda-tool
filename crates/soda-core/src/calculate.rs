//! Calculates every condition again, to compare it with Excel's results.

mod agreements;
mod links;
mod read;
mod terms;
#[cfg(test)]
mod tests;
mod volumes;

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;

pub use self::{
    agreements::{Agreements, LevelGroup, Maximum, YearRate},
    terms::{Combined, Invoicing, Level, Terms, Unit, Worth},
};
use crate::{
    check::{Acceptance, quarter_of},
    error::CoreError,
    layout::Grid,
    quarter::Quarter,
    same_amount,
};

/// The sheets a calculation needs.
#[derive(Debug, Clone, Copy)]
pub struct CalculationSheets<'a, G> {
    /// One line per condition.
    pub conditions: &'a G,
    /// The figures entered by hand.
    pub figures: &'a G,
    /// Purchase volumes per supplier.
    pub base: &'a G,
    /// General settings, with the exchange rates.
    pub info: &'a G,
}

/// Why a condition cannot be calculated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Its currency has no exchange rate.
    NoRate(String),
    /// Its supplier has no purchase volumes.
    NoVolumes,
    /// Its volumes show an error.
    VolumeError,
    /// A condition it shares a level or a maximum with is not in the workbook,
    /// does not count or cannot be calculated.
    Partner(String),
    /// Its shared levels are not as many as its discounts.
    LevelCount,
    /// A column of its line has something unexpected.
    Unclear {
        /// The column's header.
        column: String,
        /// What it shows.
        shows: String,
    },
}

/// What is a formula of its own in the workbook, so that its result is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Taken {
    /// The growth comes from another sheet.
    Growth,
    /// The levels are calculated.
    Levels,
    /// The discounts are calculated.
    Discounts,
}

/// The steps of a calculation, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Step {
    /// The volume expected for the year.
    Estimate,
    /// The volume that counts.
    Base,
    /// The growth on last year.
    Growth,
    /// The level reached.
    Level,
    /// The percentage reached.
    Percent,
    /// The value for the year.
    Value,
    /// The amounts to be invoiced.
    Quarters,
}

/// The result of every step; `None` where there is none or Excel shows an
/// error.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Results {
    /// The volume expected for the year.
    pub estimate: Option<Decimal>,
    /// The volume that counts.
    pub base: Option<Decimal>,
    /// The growth on last year.
    pub growth: Option<Decimal>,
    /// The number of the level reached.
    pub level: Option<Decimal>,
    /// The percentage reached.
    pub percent: Option<Decimal>,
    /// The value for the year in euros.
    pub value: Option<Decimal>,
    /// The amounts to be invoiced for the four quarters, in the condition's
    /// currency.
    pub quarters: [Option<Decimal>; 4],
}

/// A condition calculated by the app, next to Excel's results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calculated {
    /// Its row in the conditions sheet.
    pub row: u32,
    /// Its number.
    pub id: String,
    /// Its supplier.
    pub supplier: String,
    /// Its description.
    pub description: String,
    /// Its currency.
    pub currency: String,
    /// Units of the currency per euro.
    pub rate: Option<Decimal>,
    /// Its terms and volumes, if they are clear.
    pub terms: Option<Terms>,
    /// The app's results, or why there are none.
    pub app: Result<Results, Problem>,
    /// Excel's results.
    pub excel: Results,
    /// What was taken from Excel.
    pub taken: BTreeSet<Taken>,
    /// True if a maximum lowered its value or an amount to be invoiced.
    pub capped: bool,
    /// The steps whose results are typed into Excel, not calculated there.
    pub typed: BTreeSet<Step>,
}

/// Every condition that counts, calculated again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calculation {
    /// The quarter the workbook is set to.
    pub quarter: Option<Quarter>,
    /// The conditions, from top to bottom.
    pub conditions: Vec<Calculated>,
    /// Units of each currency per euro.
    pub rates: BTreeMap<String, Decimal>,
    /// The conditions that share levels by their formulas.
    pub linked: Vec<Linked>,
}

/// Conditions whose level formulas refer to each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linked {
    /// What the formulas seem to say.
    pub group: LevelGroup,
    /// The row with their total, if there is one.
    pub total: Option<Total>,
}

/// Excel's total of conditions that share levels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Total {
    /// Its row in the conditions sheet.
    pub row: u32,
    /// True if it counts towards the results, on top of its conditions.
    pub counts: bool,
    /// Its volume.
    pub volume: Option<Decimal>,
    /// Its volume last year.
    pub last_year: Option<Decimal>,
}

impl Calculated {
    /// What identifies it: its number, or else its supplier and description.
    pub fn member(&self) -> String {
        if self.id.is_empty() {
            format!("{}: {}", self.supplier, self.description)
        } else {
            self.id.clone()
        }
    }

    /// What to keep when the user accepts the difference. A difference in the
    /// other direction is another one.
    pub fn acceptance(&self) -> Acceptance {
        let member = self.member();
        let effect = self.effect();
        let kind = match (&self.app, effect) {
            (Err(_), _) => "unclear",
            (Ok(_), None) => "error",
            (Ok(_), Some(effect)) if effect.is_sign_negative() => "less",
            (Ok(_), Some(_)) => "more",
        };
        Acceptance {
            key: format!("calculation|{kind}|{member}"),
            members: BTreeSet::from([member]),
            effect: effect.map(|effect| effect.abs()),
        }
    }

    /// True if the app's yearly value or an amount to be invoiced is not
    /// Excel's, or if there is no result.
    pub fn differs(&self) -> bool {
        self.app.as_ref().map_or(true, |app| {
            !same(app.value, self.excel.value) || !same_quarters(app, &self.excel)
        })
    }

    /// The first step whose results differ, which is the likely reason.
    pub fn first_difference(&self) -> Option<Step> {
        let app = self.app.as_ref().ok().filter(|_| self.differs())?;
        let excel = &self.excel;
        [
            (Step::Estimate, same(app.estimate, excel.estimate)),
            (Step::Base, same(app.base, excel.base)),
            (Step::Growth, same_share(app.growth, excel.growth)),
            (Step::Level, app.level == excel.level),
            (Step::Percent, same_share(app.percent, excel.percent)),
            (Step::Value, same(app.value, excel.value)),
            (Step::Quarters, same_quarters(app, excel)),
        ]
        .into_iter()
        .find_map(|(step, same)| (!same).then_some(step))
    }

    /// How much more the app calculates than Excel, in euros: for the year,
    /// or else in the quarter that differs most. `None` if there is no
    /// difference or either has no result.
    pub fn effect(&self) -> Option<Decimal> {
        let app = self.app.as_ref().ok()?;
        if !same(app.value, self.excel.value) {
            return Some(app.value? - self.excel.value?);
        }
        app.quarters
            .into_iter()
            .zip(self.excel.quarters)
            .filter(|(app, excel)| !same(*app, *excel))
            .map(|(app, excel)| (app? - excel?).checked_div(self.rate?))
            .max_by_key(|difference| difference.map(|difference| difference.abs()))
            .flatten()
    }
}

/// True if both have no amount, or amounts that differ by a cent at most.
fn same(app: Option<Decimal>, excel: Option<Decimal>) -> bool {
    match (app, excel) {
        (Some(app), Some(excel)) => same_amount(app, excel),
        (app, excel) => app == excel,
    }
}

/// The same for shares, whose last digits differ in Excel.
fn same_share(app: Option<Decimal>, excel: Option<Decimal>) -> bool {
    match (app, excel) {
        (Some(app), Some(excel)) => (app - excel).abs() <= Decimal::new(1, 6),
        (app, excel) => app == excel,
    }
}

fn same_quarters(app: &Results, excel: &Results) -> bool {
    app.quarters
        .into_iter()
        .zip(excel.quarters)
        .all(|(app, excel)| same(app, excel))
}

/// The app's results, in the form Excel shows them.
pub(crate) fn results(terms: &Terms, rate: Decimal) -> Results {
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

/// Calculates every condition that counts, from top to bottom.
pub fn calculate<G: Grid>(sheets: &CalculationSheets<'_, G>) -> Result<Calculation, CoreError> {
    let lookup = volumes::Lookup::new(sheets.figures, sheets.base, sheets.info)?;
    Ok(Calculation {
        quarter: quarter_of(sheets.conditions, sheets.info),
        conditions: read::conditions(sheets.conditions, &lookup)?,
        rates: lookup.into_rates(),
        linked: links::linked(sheets.conditions)?,
    })
}
