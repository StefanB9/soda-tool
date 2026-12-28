//! Which suppliers have to send reports, for which periods, and how far each
//! one is.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    calendar::last_day,
    check::{head_row, is_active, is_condition},
    entered::Entered,
    error::CoreError,
    headers::Headers,
    layout::{Grid, quarter_header, text},
    quarter::Quarter,
    report::Report,
};

/// The source of figures that suppliers report.
const REPORTED: &str = "Supplier Report";

/// How often a supplier reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rhythm {
    /// Each month.
    Monthly,
    /// Each quarter.
    Quarterly,
    /// Once a year.
    Yearly,
}

impl Rhythm {
    /// All of them, the most frequent one first.
    pub const ALL: [Self; 3] = [Self::Monthly, Self::Quarterly, Self::Yearly];

    /// Its name in the database.
    pub fn code(self) -> &'static str {
        match self {
            Self::Monthly => "monthly",
            Self::Quarterly => "quarterly",
            Self::Yearly => "yearly",
        }
    }

    /// The one with a name in the database.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rhythm| rhythm.code() == code)
    }

    /// The periods of a year.
    pub fn periods(self, year: u16) -> Vec<ReportPeriod> {
        let months = match self {
            Self::Monthly => 1,
            Self::Quarterly => 3,
            Self::Yearly => 12,
        };
        let starts = (1..=12).step_by(usize::from(months));
        starts
            .map(|first| ReportPeriod {
                year,
                first,
                last: first + months - 1,
            })
            .collect()
    }
}

/// The months that a report covers. Earlier periods are smaller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReportPeriod {
    year: u16,
    /// 1 to 12.
    first: u8,
    last: u8,
}

impl ReportPeriod {
    /// The period from one month (1 to 12) to another; `None` if no supplier
    /// reports like that.
    pub fn new(year: u16, first: u8, last: u8) -> Option<Self> {
        let period = Self { year, first, last };
        let mut rhythms = Rhythm::ALL.into_iter();
        rhythms
            .any(|rhythm| rhythm.periods(year).contains(&period))
            .then_some(period)
    }

    /// The year.
    pub fn year(self) -> u16 {
        self.year
    }

    /// The first and the last month, 1 to 12.
    pub fn months(self) -> (u8, u8) {
        (self.first, self.last)
    }

    /// True once it is over on a day counted from 1970-01-01.
    pub fn is_over(self, day: u32) -> bool {
        last_day(self.year, self.last).is_some_and(|last| last < day)
    }

    /// The quarters whose figures it fills; `None` for a month, because its
    /// quarter does not say which months are in it.
    fn quarters(self) -> Option<std::ops::RangeInclusive<u8>> {
        let is_month = self.first == self.last;
        (!is_month).then(|| self.first.div_ceil(3)..=self.last.div_ceil(3))
    }
}

/// How far a report is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReportStep {
    /// Nobody asked for it.
    Missing,
    /// The user asked for it.
    Requested,
    /// The user has it.
    Arrived,
    /// Its figures are in the workbook.
    Entered,
}

/// What is known about a supplier's report for one period. Days are counted
/// from 1970-01-01.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReportStatus {
    /// The day it was requested.
    pub requested: Option<u32>,
    /// The day it arrived.
    pub arrived: Option<u32>,
    /// The day the user said that it is entered.
    pub entered: Option<u32>,
    /// True if it is not entered although the workbook has figures.
    pub is_open: bool,
    /// The user's note.
    pub note: String,
}

impl ReportStatus {
    /// How far it is; `in_workbook` if the workbook has all of its figures.
    pub fn step(&self, in_workbook: bool) -> ReportStep {
        if self.entered.is_some() || (in_workbook && !self.is_open) {
            ReportStep::Entered
        } else if self.arrived.is_some() {
            ReportStep::Arrived
        } else if self.requested.is_some() {
            ReportStep::Requested
        } else {
            ReportStep::Missing
        }
    }

    /// The day of a step.
    pub fn day(&self, step: ReportStep) -> Option<u32> {
        match step {
            ReportStep::Missing => None,
            ReportStep::Requested => self.requested,
            ReportStep::Arrived => self.arrived,
            ReportStep::Entered => self.entered,
        }
    }

    /// Goes to a step on a day. Earlier steps keep their days, later ones are
    /// taken back.
    pub fn set(&mut self, step: ReportStep, day: u32, in_workbook: bool) {
        let days = [
            (ReportStep::Requested, &mut self.requested),
            (ReportStep::Arrived, &mut self.arrived),
            (ReportStep::Entered, &mut self.entered),
        ];
        for (own, known) in days {
            if own > step {
                *known = None;
            } else if own == step {
                *known = known.or(Some(day));
            }
        }
        self.is_open = in_workbook && step != ReportStep::Entered;
    }
}

/// A row of the manual figures that a supplier's report fills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportingRow {
    /// Its row in the sheet.
    pub row: u32,
    /// Its description.
    pub name: String,
    /// True for each quarter with a figure, 0 included.
    pub entered: [bool; 4],
}

/// A supplier with active conditions that need its reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReportingSupplier {
    /// How many conditions need them.
    pub conditions: usize,
    /// The rows that these conditions use.
    pub rows: Vec<ReportingRow>,
}

impl ReportingSupplier {
    /// How many of the rows have figures for a period; `None` if the workbook
    /// cannot tell.
    pub fn entered(&self, period: ReportPeriod) -> Option<usize> {
        let quarters = period.quarters()?;
        let has_all = |row: &&ReportingRow| {
            let mut quarters = quarters.clone();
            quarters.all(|number| {
                let place = usize::from(number).checked_sub(1);
                place.and_then(|place| row.entered.get(place)) == Some(&true)
            })
        };
        Some(self.rows.iter().filter(has_all).count())
    }

    /// True if every row has figures for a period.
    pub fn is_entered(&self, period: ReportPeriod) -> bool {
        !self.rows.is_empty() && self.entered(period) == Some(self.rows.len())
    }
}

/// What a workbook says about suppliers that report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reporting {
    /// The year of its figures.
    pub year: u16,
    /// The suppliers by their names.
    pub suppliers: BTreeMap<String, ReportingSupplier>,
}

/// Finds the suppliers with active conditions from reports in the sheets with
/// the conditions and the manual figures.
pub fn read_reporting(conditions: &impl Grid, figures: &impl Grid) -> Result<Reporting, CoreError> {
    let head = head_row(conditions)?;
    let headers = Headers::read(conditions, head);
    let id = headers.named("Condition ID")?;
    let supplier = headers.named("Supplier (manual)")?;
    let source = headers.named("Match Manual Entries")?;
    let identifier = headers.named("Identifier (for match only)")?;
    let agreement = headers.named("status of agreement (categorisation)")?;
    let excluded = headers.named("Condition to be not considered")?;
    let mut suppliers: BTreeMap<String, ReportingSupplier> = BTreeMap::new();
    let mut used: BTreeSet<(String, String)> = BTreeSet::new();
    for row in head + 1..=conditions.size().0 {
        let own = |column| text(conditions, row, column);
        let name = own(supplier);
        let counts = is_condition(&own(id), &name) && is_active(&own(agreement), &own(excluded));
        if counts && own(source) == REPORTED {
            used.insert((name.clone(), own(identifier)));
            suppliers.entry(name).or_default().conditions += 1;
        }
    }
    let (head, _) = quarter_header(figures)?;
    let columns = Headers::read(figures, head);
    let supplier = columns.named("Supplier")?;
    let description = columns.named("Description")?;
    let source = columns.named("Type of manual entry")?;
    let entered = Entered::read(figures)?;
    for row in head + 1..=figures.size().0 {
        let own = |column| text(figures, row, column);
        let key = (own(supplier), own(description));
        if own(source) == REPORTED
            && used.contains(&key)
            && let Some(supplier) = suppliers.get_mut(&key.0)
        {
            supplier.rows.push(ReportingRow {
                row,
                name: key.1,
                entered: entered.quarters(row),
            });
        }
    }
    Ok(Reporting {
        year: headers.latest_year("Base")?,
        suppliers,
    })
}

impl Report {
    /// The periods of a rhythm that the report covers to their ends.
    pub fn periods(&self, rhythm: Rhythm) -> Vec<ReportPeriod> {
        let months = self.lines.iter().map(|line| line.month);
        let months: BTreeSet<u8> = months.collect();
        let (Some(first), Some(last)) = (months.first(), months.last()) else {
            return Vec::new();
        };
        let mut periods = rhythm.periods(self.year);
        periods.retain(|period| (*first..=*last).contains(&period.last));
        periods
    }
}

/// The period as a quarter, if it is one.
impl TryFrom<ReportPeriod> for Quarter {
    type Error = ();

    fn try_from(period: ReportPeriod) -> Result<Self, ()> {
        let is_quarter = period.last - period.first == 2;
        let quarter = Self::of_month(period.year, period.last);
        quarter.filter(|_| is_quarter).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};
    use proptest::prelude::*;
    use rust_decimal::Decimal;

    use super::*;
    use crate::{
        layout::test_support::Cells,
        report::{ReportFormat, ReportLine, ReportedVat},
    };

    const HEAD: [&str; 7] = [
        "Condition ID",
        "Supplier (manual)",
        "Match Manual Entries",
        "Identifier (for match only)",
        "status of agreement (categorisation)",
        "Condition to be not considered",
        "Base 2026",
    ];
    const FIGURES: [&str; 7] = [
        "Supplier",
        "Description",
        "Type of manual entry",
        "Q1",
        "Q2",
        "Q3",
        "Q4",
    ];

    fn quarter(number: u8) -> Result<ReportPeriod> {
        ReportPeriod::new(2026, number * 3 - 2, number * 3).context("no quarter")
    }

    #[test]
    fn test_periods_cover_the_year() -> Result<()> {
        let counts = Rhythm::ALL.map(|rhythm| rhythm.periods(2026).len());
        assert_eq!(counts, [12, 4, 1]);
        for rhythm in Rhythm::ALL {
            assert_eq!(Rhythm::from_code(rhythm.code()), Some(rhythm));
        }
        assert_eq!(Rhythm::from_code("daily"), None);
        assert_eq!(ReportPeriod::new(2026, 2, 4), None);
        let year = ReportPeriod::new(2026, 1, 12).context("no year")?;
        assert_eq!((year.year(), year.months()), (2026, (1, 12)));
        assert_eq!(
            Quarter::try_from(quarter(2)?),
            Ok(Quarter::new(2026, 2).context("Q2")?)
        );
        assert_eq!(Quarter::try_from(year), Err(()));
        // 2026-09-30 is day 20,726.
        assert!(!quarter(3)?.is_over(20_726));
        assert!(quarter(3)?.is_over(20_727));
        Ok(())
    }

    #[test]
    fn test_step_follows_what_the_user_said_last() {
        let mut status = ReportStatus::default();
        assert_eq!(status.step(false), ReportStep::Missing);
        assert_eq!(
            status.step(true),
            ReportStep::Entered,
            "the workbook has it"
        );
        status.set(ReportStep::Requested, 5, false);
        status.set(ReportStep::Arrived, 8, false);
        assert_eq!(status.step(false), ReportStep::Arrived);
        assert_eq!(status.day(ReportStep::Requested), Some(5));
        assert_eq!(status.day(ReportStep::Arrived), Some(8));
        status.set(ReportStep::Arrived, 9, false);
        assert_eq!(status.arrived, Some(8), "the first day counts");
        status.set(ReportStep::Entered, 9, false);
        assert_eq!(status.step(false), ReportStep::Entered);
        // The figures in the workbook are only a first part.
        status.set(ReportStep::Requested, 10, true);
        assert_eq!(status.step(true), ReportStep::Requested);
        assert_eq!((status.arrived, status.entered), (None, None));
        assert_eq!(status.day(ReportStep::Missing), None);
    }

    #[test]
    fn test_read_reporting_takes_active_conditions_with_reports() -> Result<()> {
        let conditions = Cells::new(
            3,
            &[
                &HEAD,
                &["W-1", "Acme", "Supplier Report", "Total", "certain", "", ""],
                &["W-2", "Acme", "Supplier Report", "Total", "certain", "", ""],
                &["W-3", "Acme", "Supplier Report", "Dry", "certain", "", ""],
                &["W-4", "Acme", "SAP", "Wet", "certain", "", ""],
                &["W-5", "Bolt", "Supplier Report", "Total", "old", "", ""],
                &[
                    "W-6",
                    "Cork",
                    "Supplier Report",
                    "Total",
                    "certain",
                    "46000",
                    "",
                ],
                &["W-7", "Dune", "Supplier Report", "Total", "certain", "", ""],
            ],
        );
        let figures = Cells::new(
            2,
            &[
                &FIGURES,
                &["Acme", "Total", "Supplier Report", "5", "0", "7", ""],
                &["Acme", "Dry", "Supplier Report", "5", "0", "", ""],
                &["Acme", "Snacks", "Supplier Report", "", "", "", ""],
                &["Acme", "Total", "SAP", "", "", "", ""],
                &["Bolt", "Total", "Supplier Report", "1", "1", "1", "1"],
            ],
        );
        let reporting = read_reporting(&conditions, &figures)?;
        assert_eq!(reporting.year, 2026);
        let names: Vec<_> = reporting.suppliers.keys().map(String::as_str).collect();
        assert_eq!(names, ["Acme", "Dune"]);
        let acme = reporting.suppliers.get("Acme").context("no Acme")?;
        assert_eq!(acme.conditions, 3);
        let rows: Vec<_> = acme
            .rows
            .iter()
            .map(|row| (row.row, row.name.as_str()))
            .collect();
        assert_eq!(rows, [(3, "Total"), (4, "Dry")]);
        assert!(acme.is_entered(quarter(2)?), "0 is a figure");
        assert_eq!(acme.entered(quarter(3)?), Some(1));
        assert!(!acme.is_entered(quarter(3)?));
        let year = ReportPeriod::new(2026, 1, 12).context("no year")?;
        assert_eq!(acme.entered(year), Some(0));
        let month = ReportPeriod::new(2026, 1, 1).context("no month")?;
        assert_eq!(acme.entered(month), None, "its quarter does not tell");
        let dune = reporting.suppliers.get("Dune").context("no Dune")?;
        assert!(!dune.is_entered(quarter(1)?), "it has no row");
        Ok(())
    }

    fn report(months: &[u8]) -> Report {
        Report {
            format: ReportFormat::Turnover,
            supplier: None,
            year: 2026,
            currency: "EUR".to_owned(),
            lines: months
                .iter()
                .map(|month| ReportLine {
                    group: String::new(),
                    place: String::new(),
                    country: None,
                    month: *month,
                    vat: ReportedVat::Unknown,
                    amount: Decimal::ONE,
                })
                .collect(),
            stated_total: None,
        }
    }

    #[test]
    fn test_report_covers_periods_to_their_ends() -> Result<()> {
        let quarters = |months: &[u8]| report(months).periods(Rhythm::Quarterly);
        assert_eq!(quarters(&[7, 9]), [quarter(3)?]);
        assert_eq!(quarters(&[1, 2, 4, 6, 7]), [quarter(1)?, quarter(2)?]);
        assert_eq!(quarters(&[7, 8]), []);
        assert_eq!(quarters(&[]), []);
        assert_eq!(report(&[2, 3]).periods(Rhythm::Monthly).len(), 2);
        assert_eq!(report(&[1, 12]).periods(Rhythm::Yearly).len(), 1);
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_set_always_leads_to_that_step(
            steps in prop::collection::vec((0_usize..4, 1_u32..100, any::<bool>()), 1..8),
        ) {
            const STEPS: [ReportStep; 4] = [
                ReportStep::Missing,
                ReportStep::Requested,
                ReportStep::Arrived,
                ReportStep::Entered,
            ];
            let mut status = ReportStatus::default();
            for (step, day, in_workbook) in steps {
                let Some(step) = STEPS.get(step).copied() else {
                    continue;
                };
                status.set(step, day, in_workbook);
                prop_assert_eq!(status.step(in_workbook), step);
            }
        }
    }
}
