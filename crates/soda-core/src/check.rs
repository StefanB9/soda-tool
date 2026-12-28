//! Checks the inside of a workbook that Excel has recalculated.

mod conditions;
mod errors;
mod rules;
#[cfg(test)]
mod tests;
mod unusual;

use std::{cmp::Reverse, collections::BTreeSet};

use rust_decimal::Decimal;

pub use self::unusual::{Discount, KnownDiscounts};
use self::{
    conditions::Condition,
    errors::Sorted,
    rules::{Findings, Lookup},
};
pub(crate) use self::{
    conditions::{head_row, header, is_active, is_condition, number},
    errors::{EXCEL_TO_1970, quarter_of},
    rules::{FigureKey, figure_key, key_header},
};
use crate::{
    error::CoreError,
    layout::Grid,
    quarter::Quarter,
    snapshot::{Snapshot, unique},
    source::Data,
};

/// The sheet with the conditions.
pub const CONDITIONS: &str = "Combined - Details";
/// The sheet with general settings.
pub const INFO: &str = "Info";
/// The sheet that says which VAT accounts have bookings.
pub const SPLIT: &str = "FC Split quarterly";

/// A cell that shows an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorCell {
    /// Its sheet.
    pub sheet: String,
    /// Its row.
    pub row: u32,
    /// Its column.
    pub column: u32,
    /// The error, such as `#DIV/0!`.
    pub code: String,
}

/// The sheets a check looks at.
#[derive(Debug, Clone, Copy)]
pub struct CheckSheets<'a, G> {
    /// One line per condition.
    pub conditions: &'a G,
    /// The figures entered by hand.
    pub figures: &'a G,
    /// Purchase volumes per supplier.
    pub base: &'a G,
    /// Estimates per quarter and supplier.
    pub estimates: &'a G,
    /// General settings.
    pub info: &'a G,
    /// The quarter the tax split is set to.
    pub split: Option<Quarter>,
    /// Every cell of the workbook that shows an error.
    pub errors: &'a [ErrorCell],
}

/// How much a finding matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    /// A condition's amount is or may be wrong.
    Affects,
    /// An entry is probably a typing mistake.
    Unusual,
    /// A sheet is older than its source.
    Outdated,
    /// No condition depends on it.
    Harmless,
}

/// A row with a condition's figures under another supplier's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elsewhere {
    /// The row in the sheet with the figures.
    pub row: u32,
    /// The supplier it is entered for.
    pub supplier: String,
}

/// Why a condition shows an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorReason {
    /// The supplier has no purchase volumes.
    NotInBase,
    /// The supplier has no estimates.
    NotInEstimates,
    /// The row with its figures shows an error itself.
    Figures(u32),
    /// Only the supplier's country is missing.
    NoCountry,
    /// Not known.
    Unknown,
}

/// What is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cause {
    /// No row has the condition's figures.
    NoRow {
        /// The condition's supplier.
        supplier: String,
        /// The description it looks for.
        identifier: String,
        /// Where the figures probably are.
        elsewhere: Option<Elsewhere>,
    },
    /// Conditions have figures, but all are 0.
    NoBase,
    /// Conditions show an error.
    Error {
        /// Their supplier.
        supplier: String,
        /// Why.
        reason: ErrorReason,
    },
    /// Services whose net amounts differ from what is to be invoiced.
    Service {
        /// Their supplier.
        supplier: String,
        /// The missing country leaves the tax rate empty.
        no_country: bool,
    },
    /// Conditions that count have the same number.
    SameNumber {
        /// The number.
        condition: String,
    },
    /// A level starts lower or gives less than the one before it.
    LevelOrder {
        /// The conditions' supplier.
        supplier: String,
    },
    /// Levels start at the same value, so the lower one has no effect.
    SameStart {
        /// The conditions' supplier.
        supplier: String,
    },
    /// A high discount is new or has changed.
    HighDiscount {
        /// The condition.
        condition: String,
        /// Its supplier.
        supplier: String,
        /// The discount, such as 0.2 for 20%.
        percent: Decimal,
        /// What it was before.
        before: Option<Decimal>,
    },
    /// The workbook's check of a condition's status.
    Status,
    /// The workbook's check of the mark for shares from a report.
    Marker,
    /// The sheets are set to different quarters.
    Period,
    /// Checks of the conditions sheet that do not work any more.
    BrokenChecks,
    /// A sheet differs from the file it takes its data from.
    Outdated {
        /// The data.
        data: Data,
        /// Only months after the workbook's quarter differ.
        running: bool,
    },
    /// A query of the workbook filters on another year.
    QueryYear {
        /// The query.
        query: String,
        /// The year.
        year: u16,
    },
    /// Errors on a sheet that reach no condition.
    Errors {
        /// The sheet.
        sheet: String,
    },
}

/// Where a finding shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    /// The sheet.
    pub sheet: String,
    /// The cell or cells, such as `B7`.
    pub cell: String,
    /// What it is about: a condition or a column.
    pub about: String,
    /// What it shows.
    pub shows: String,
    /// The finding's member it belongs to.
    pub member: String,
    /// The money at stake here in euros, if it can be calculated.
    pub effect: Option<Decimal>,
}

/// Something wrong, with everything that has the same cause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// What is wrong.
    pub cause: Cause,
    /// The conditions or columns with this cause.
    pub members: BTreeSet<String>,
    /// Where it shows.
    pub places: Vec<Place>,
    /// The money at stake in euros, if it can be calculated.
    pub effect: Option<Decimal>,
}

/// What a user accepted, to recognise it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acceptance {
    /// The finding's lasting identity.
    pub key: String,
    /// Its members at that time.
    pub members: BTreeSet<String>,
    /// Its effect at that time.
    pub effect: Option<Decimal>,
}

impl Acceptance {
    /// True if `now` is no worse than what was accepted.
    pub fn covers(&self, now: &Self) -> bool {
        // Less than a cent more is rounding.
        let limit = self.effect.unwrap_or_default() + Decimal::new(1, 2);
        now.key == self.key
            && now.members.is_subset(&self.members)
            && now.effect.is_none_or(|effect| effect < limit)
    }
}

/// The result of a check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Check {
    /// The quarter the conditions are set to.
    pub quarter: Option<Quarter>,
    /// The findings: the most important group first, then by effect.
    pub findings: Vec<Finding>,
    /// The key figures, to compare them with another copy.
    pub snapshot: Snapshot,
    /// The highest discount of each condition that counts.
    pub discounts: Vec<Discount>,
}

impl Finding {
    /// The group it belongs to.
    pub fn group(&self) -> Group {
        match self.cause {
            Cause::BrokenChecks | Cause::Errors { .. } => Group::Harmless,
            Cause::Outdated { .. } | Cause::QueryYear { .. } => Group::Outdated,
            Cause::SameNumber { .. }
            | Cause::LevelOrder { .. }
            | Cause::SameStart { .. }
            | Cause::HighDiscount { .. } => Group::Unusual,
            _ => Group::Affects,
        }
    }

    /// Its lasting identity, the same in every copy of the workbook.
    pub fn key(&self) -> String {
        match &self.cause {
            Cause::NoRow {
                supplier,
                identifier,
                ..
            } => format!(
                "no row|{}|{}",
                supplier.to_lowercase(),
                identifier.to_lowercase()
            ),
            Cause::NoBase => "no base".to_owned(),
            Cause::Error { supplier, reason } => {
                let reason = match reason {
                    ErrorReason::NotInBase => "not in base",
                    ErrorReason::NotInEstimates => "not in estimates",
                    // Rows move when others are inserted.
                    ErrorReason::Figures(_) => "figures",
                    ErrorReason::NoCountry => "no country",
                    ErrorReason::Unknown => "unknown",
                };
                format!("error|{reason}|{}", supplier.to_lowercase())
            }
            Cause::Service { supplier, .. } => format!("service|{}", supplier.to_lowercase()),
            Cause::SameNumber { condition } => {
                format!("same number|{}", condition.to_lowercase())
            }
            Cause::LevelOrder { supplier } => {
                format!("level order|{}", supplier.to_lowercase())
            }
            Cause::SameStart { supplier } => format!("same start|{}", supplier.to_lowercase()),
            Cause::HighDiscount {
                condition, percent, ..
            } => format!("high discount|{condition}|{percent}"),
            Cause::Status => "status".to_owned(),
            Cause::Marker => "marker".to_owned(),
            Cause::Period => "period".to_owned(),
            Cause::BrokenChecks => "broken checks".to_owned(),
            Cause::Outdated { data, running } => {
                let months = if *running { "running" } else { "closed" };
                format!("outdated|{data:?}|{months}")
            }
            Cause::QueryYear { query, .. } => format!("query year|{query}"),
            Cause::Errors { sheet } => format!("errors|{sheet}"),
        }
    }

    /// True if its members are conditions that are accepted one by one.
    pub fn is_by_condition(&self) -> bool {
        matches!(
            self.cause,
            Cause::NoRow { .. }
                | Cause::NoBase
                | Cause::Error { .. }
                | Cause::Service { .. }
                | Cause::LevelOrder { .. }
                | Cause::SameStart { .. }
                | Cause::Status
                | Cause::Marker
        )
    }

    /// What to keep when the user accepts it for one of its members.
    pub fn member_acceptance(&self, member: &str) -> Acceptance {
        let effects = self.places.iter().filter(|place| place.member == member);
        Acceptance {
            // The database's format 16 builds the same keys.
            key: format!("{}|condition|{member}", self.key()),
            members: BTreeSet::from([member.to_owned()]),
            effect: effects
                .filter_map(|place| place.effect)
                .reduce(|a, b| a + b),
        }
    }

    /// What to keep when the user accepts it as a whole.
    pub fn acceptance(&self) -> Acceptance {
        Acceptance {
            key: self.key(),
            members: self.members.clone(),
            effect: self.effect,
        }
    }

    /// True if it is no worse than when it was accepted.
    pub fn is_covered_by(&self, accepted: &Acceptance) -> bool {
        accepted.covers(&self.acceptance())
    }
}

/// Checks a workbook.
pub fn check<G: Grid>(sheets: &CheckSheets<'_, G>) -> Result<Check, CoreError> {
    let (columns, conditions) = conditions::read(sheets.conditions)?;
    let lookup = Lookup::new(sheets)?;
    let errors = Sorted::new(sheets, &columns, &conditions);
    let mut found = Findings::default();
    let quarter = errors::quarters(sheets, &mut found);
    rules::without_figures(&conditions, &columns, &lookup, quarter, &mut found);
    let explained = rules::own_checks(sheets.conditions, &conditions, &columns, &mut found);
    rules::with_errors(
        &conditions,
        &columns,
        &lookup,
        &errors.conditions,
        &explained,
        &mut found,
    );
    let discounts = unusual::unusual(sheets.conditions, &conditions, &columns, &mut found);
    errors.harmless(sheets.conditions, &columns, &mut found);
    let mut findings = found.into_list();
    // A wrong quarter makes everything else doubtful, so it comes first.
    findings.sort_by_key(|finding| {
        (
            finding.group(),
            finding.cause != Cause::Period,
            Reverse(finding.effect),
        )
    });
    let snapshot = Snapshot {
        quarter,
        conditions: unique(conditions.iter().map(Condition::figures), |id, number| {
            format!("{id} ({number})")
        }),
        figures: lookup.snapshot(),
    };
    Ok(Check {
        quarter,
        findings,
        snapshot,
        discounts,
    })
}
