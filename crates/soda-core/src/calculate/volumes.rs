//! The purchase volumes and exchange rates of the workbook.

use std::collections::{BTreeMap, HashMap, hash_map::Entry};

use rust_decimal::Decimal;

use crate::{
    check::{FigureKey, figure_key, header, key_header, number},
    entered::Entered,
    error::CoreError,
    layout::{Grid, HEADER_ROWS, Value, quarter_header, text},
};

/// The label above the names of the currencies; the rates are to their right.
const RATES: &str = "Exchange rates";

/// The volumes a condition can apply to; `None` where a cell shows an error.
#[derive(Debug, Clone, Copy)]
pub(super) struct Volumes {
    /// The volume expected for the year.
    pub(super) estimate: Option<Decimal>,
    /// Last year's volume.
    pub(super) last_year: Option<Decimal>,
    /// The volumes of the four quarters.
    pub(super) quarters: [Option<Decimal>; 4],
    /// The quarters with a figure entered by hand, even if it is 0.
    pub(super) entered: [bool; 4],
}

impl Volumes {
    /// Nothing bought.
    const NONE: Self = Self {
        estimate: Some(Decimal::ZERO),
        last_year: Some(Decimal::ZERO),
        quarters: [Some(Decimal::ZERO); 4],
        entered: [false; 4],
    };

    /// Reads a row's volumes from the given columns.
    fn read(grid: &impl Grid, row: u32, columns: &Columns) -> Self {
        let volume = |column| match grid.content(row, column).value {
            Value::Number(number) => Some(number),
            Value::Error(_) => None,
            Value::Empty | Value::Text(_) | Value::Other => Some(Decimal::ZERO),
        };
        Self {
            estimate: volume(columns.estimate),
            last_year: volume(columns.last_year),
            quarters: columns.quarters.map(volume),
            entered: [false; 4],
        }
    }

    /// The sum of two rows; an error stays an error.
    fn plus(self, other: Self) -> Self {
        let sum = |a: Option<Decimal>, b: Option<Decimal>| Some(a? + b?);
        let [q1, q2, q3, q4] = self.quarters;
        let [r1, r2, r3, r4] = other.quarters;
        let [a1, a2, a3, a4] = self.entered;
        let [b1, b2, b3, b4] = other.entered;
        Self {
            estimate: sum(self.estimate, other.estimate),
            last_year: sum(self.last_year, other.last_year),
            quarters: [sum(q1, r1), sum(q2, r2), sum(q3, r3), sum(q4, r4)],
            entered: [a1 && b1, a2 && b2, a3 && b3, a4 && b4],
        }
    }
}

/// Where a sheet has its volumes.
struct Columns {
    estimate: u32,
    last_year: u32,
    quarters: [u32; 4],
}

/// Everything conditions look up in other sheets.
pub(super) struct Lookup {
    /// Volumes by supplier and contractor.
    suppliers: HashMap<String, Volumes>,
    /// Figures entered by hand, by supplier and description.
    figures: HashMap<FigureKey, Volumes>,
    /// Units of a currency per euro.
    rates: BTreeMap<String, Decimal>,
}

impl Lookup {
    pub(super) fn new<G: Grid>(figures: &G, base: &G, info: &G) -> Result<Self, CoreError> {
        Ok(Self {
            suppliers: suppliers(base)?,
            figures: by_hand(figures)?,
            rates: rates(info)?,
        })
    }

    /// A supplier's volumes.
    pub(super) fn supplier(&self, key: &str) -> Option<Volumes> {
        self.suppliers.get(&key.to_lowercase()).copied()
    }

    /// The figures entered by hand. No row means nothing bought, as in Excel;
    /// the check page reports it.
    pub(super) fn figures(&self, supplier: &str, description: &str) -> Volumes {
        self.figures
            .get(&figure_key(supplier, description))
            .copied()
            .unwrap_or(Volumes::NONE)
    }

    /// Units of each currency per euro.
    pub(super) fn into_rates(self) -> BTreeMap<String, Decimal> {
        self.rates
    }

    /// Units of a currency per euro.
    pub(super) fn rate(&self, currency: &str) -> Option<Decimal> {
        self.rates.get(currency).copied()
    }
}

/// The first column of a row whose header fits.
fn find(
    grid: &impl Grid,
    head: u32,
    name: &str,
    fits: impl Fn(&str) -> bool,
) -> Result<u32, CoreError> {
    let (_, last_column) = grid.size();
    (1..=last_column)
        .find(|&column| fits(&header(grid, head, column)))
        .ok_or_else(|| CoreError::NoColumn(name.to_owned()))
}

fn suppliers(grid: &impl Grid) -> Result<HashMap<String, Volumes>, CoreError> {
    let (head, key) = key_header(grid)?;
    let quarter = |quarter: &str| {
        let start = format!("Sum of PV {quarter} ");
        find(grid, head, start.trim_end(), |text| {
            text.starts_with(&start)
        })
    };
    let columns = Columns {
        estimate: find(grid, head, "Sum of PV YE (est.)", |text| {
            text.starts_with("Sum of PV ") && text.ends_with("YE (est.)")
        })?,
        last_year: find(grid, head, "Sum of PV FY", |text| {
            text.starts_with("Sum of PV ") && text.ends_with(" FY")
        })?,
        quarters: [
            quarter("Q1")?,
            quarter("Q2")?,
            quarter("Q3")?,
            quarter("Q4")?,
        ],
    };
    let mut found = HashMap::new();
    for row in head + 1..=grid.size().0 {
        let key = text(grid, row, key).to_lowercase();
        // Excel uses the first of two equal entries.
        if !key.is_empty()
            && let Entry::Vacant(entry) = found.entry(key)
        {
            entry.insert(Volumes::read(grid, row, &columns));
        }
    }
    Ok(found)
}

fn by_hand(grid: &impl Grid) -> Result<HashMap<FigureKey, Volumes>, CoreError> {
    let (head, first) = quarter_header(grid)?;
    let named = |name: &str| find(grid, head, name, |text| text.eq_ignore_ascii_case(name));
    let supplier = named("Supplier")?;
    let description = named("Description")?;
    let columns = Columns {
        estimate: named("PV YE est.")?,
        last_year: find(grid, head, "PV with a year", |text| {
            text.strip_prefix("PV ")
                .is_some_and(|year| year.len() == 4 && year.parse::<u16>().is_ok())
        })?,
        quarters: [first, first + 1, first + 2, first + 3],
    };
    let entered = Entered::read(grid)?;
    let mut found: HashMap<FigureKey, Volumes> = HashMap::new();
    for row in head + 1..=grid.size().0 {
        let name = text(grid, row, supplier);
        if name.is_empty() {
            continue;
        }
        let volumes = Volumes {
            entered: entered.quarters(row),
            ..Volumes::read(grid, row, &columns)
        };
        // Excel adds rows with equal names.
        found
            .entry(figure_key(&name, &text(grid, row, description)))
            .and_modify(|sum| *sum = sum.plus(volumes))
            .or_insert(volumes);
    }
    Ok(found)
}

fn rates(grid: &impl Grid) -> Result<BTreeMap<String, Decimal>, CoreError> {
    let (last_row, last_column) = grid.size();
    let (head, column) = (1..=last_row.min(HEADER_ROWS))
        .flat_map(|row| (1..=last_column).map(move |column| (row, column)))
        .find(|&(row, column)| text(grid, row, column) == RATES)
        .ok_or(CoreError::MissingHeader("label \"Exchange rates\""))?;
    Ok((head + 1..=last_row)
        .map(|row| (row, text(grid, row, column)))
        .take_while(|(_, currency)| !currency.is_empty())
        .filter_map(|(row, currency)| {
            let rate = number(&grid.content(row, column + 1).value)?;
            (rate > Decimal::ZERO).then_some((currency, rate))
        })
        .collect())
}
