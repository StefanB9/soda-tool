//! Reads the sheet with one line per condition.

use rust_decimal::Decimal;

use crate::{
    error::CoreError,
    layout::{Grid, HEADER_ROWS, Value, text},
    snapshot::ConditionFigures,
};

/// The first column's header, which marks the header row.
const ID: &str = "Condition ID";

/// The columns the rules need.
#[derive(Debug, Clone)]
pub(super) struct Columns {
    /// The row of the headers.
    pub(super) head: u32,
    pub(super) id: u32,
    supplier: u32,
    key: u32,
    description: u32,
    considered: u32,
    pub(super) agreement: u32,
    excluded: u32,
    source: u32,
    identifier: u32,
    rate: u32,
    pub(super) base: u32,
    percent: u32,
    value: u32,
    pub(super) status_check: u32,
    pub(super) marker_check: u32,
    pub(super) country: u32,
    net: [u32; 4],
    open: u32,
    pub(super) service_check: u32,
    pub(super) discount_in: u32,
    /// Where each level starts, and its discount.
    pub(super) levels: Vec<(u32, u32)>,
}

/// A condition's line.
#[derive(Debug, Clone)]
pub(super) struct Condition {
    pub(super) row: u32,
    pub(super) id: String,
    pub(super) supplier: String,
    /// Supplier and contractor, as the sheets with volumes name them.
    pub(super) key: String,
    pub(super) description: String,
    pub(super) service: bool,
    /// The agreement's status, such as "certain".
    pub(super) agreement: String,
    /// True if it counts towards the results.
    pub(super) active: bool,
    /// Where its figures come from; "" for the purchase volumes.
    pub(super) source: String,
    pub(super) identifier: String,
    /// Units of the currency per euro.
    pub(super) rate: Option<Decimal>,
    pub(super) base: Value,
    /// The discount reached, such as 0.02 for 2%.
    pub(super) percent: Option<Decimal>,
    pub(super) value: Value,
    /// The net amounts of all quarters.
    pub(super) net: Decimal,
    /// The amount still to be invoiced.
    pub(super) open: Decimal,
}

impl Condition {
    /// What identifies it in a finding: its number, or else its description.
    pub(super) fn member(&self) -> String {
        if self.id.is_empty() {
            format!("{}: {}", self.supplier, self.description)
        } else {
            self.id.clone()
        }
    }

    /// Its name and key figures, to compare them with another copy.
    pub(super) fn figures(&self) -> (String, ConditionFigures) {
        let figures = ConditionFigures {
            supplier: self.supplier.clone(),
            description: self.description.clone(),
            status: self.status(),
            percent: self.percent,
            base: number(&self.base),
            value: number(&self.value),
        };
        (self.member(), figures)
    }

    /// The agreement's status, and whether the condition counts.
    pub(super) fn status(&self) -> String {
        if self.active {
            self.agreement.clone()
        } else {
            format!("{}, not considered", self.agreement)
        }
    }

    /// Supplier, number and description for the reader.
    pub(super) fn about(&self) -> String {
        if self.id.is_empty() {
            self.member()
        } else {
            format!("{}, {}: {}", self.supplier, self.id, self.description)
        }
    }
}

/// A header with single spaces.
pub(crate) fn header(grid: &impl Grid, row: u32, column: u32) -> String {
    let text = text(grid, row, column);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The row with the headers of the conditions sheet.
pub(crate) fn head_row(grid: &impl Grid) -> Result<u32, CoreError> {
    let (last_row, last_column) = grid.size();
    (1..=last_row.min(HEADER_ROWS))
        .find(|&row| (1..=last_column).any(|column| text(grid, row, column) == ID))
        .ok_or(CoreError::MissingHeader(
            "row with the column \"Condition ID\"",
        ))
}

/// True if a line holds a condition. The last line is a template with a number
/// such as `_TEMP`.
pub(crate) fn is_condition(id: &str, supplier: &str) -> bool {
    !supplier.is_empty() && !id.starts_with('_')
}

/// True if a condition counts towards the results.
pub(crate) fn is_active(agreement: &str, excluded: &str) -> bool {
    !matches!(agreement, "old" | "improbable") && excluded.is_empty()
}

/// Finds the columns by their headers and reads every condition.
pub(super) fn read(grid: &impl Grid) -> Result<(Columns, Vec<Condition>), CoreError> {
    let (last_row, last_column) = grid.size();
    let head = head_row(grid)?;
    let headers: Vec<(u32, String)> = (1..=last_column)
        .map(|column| (column, header(grid, head, column)))
        .collect();
    let find = |fits: &dyn Fn(&str) -> bool, name| {
        headers
            .iter()
            .find(|(_, header)| fits(header))
            .map(|(column, _)| *column)
            .ok_or(CoreError::MissingHeader(name))
    };
    let named = |header: &str, name| find(&|text| text == header, name);
    let base = headers
        .iter()
        .filter_map(|(column, header)| {
            let year: u16 = header.strip_prefix("Base ")?.parse().ok()?;
            Some((year, *column))
        })
        .max()
        .ok_or(CoreError::MissingHeader("column \"Base\" with a year"))?
        .1;
    let level = |number: u32| {
        let of = |kind| {
            let name = format!("{kind} level {number}");
            find(
                &|text| text == name,
                "column \"Growth level 1\" or \"Discount level 1\"",
            )
        };
        Ok::<_, CoreError>((of("Growth")?, of("Discount")?))
    };
    let mut levels = vec![level(1)?];
    levels.extend((2..).map_while(|number| level(number).ok()));
    let columns = Columns {
        head,
        id: named(ID, "column \"Condition ID\"")?,
        supplier: named("Supplier (manual)", "column \"Supplier (manual)\"")?,
        key: named(
            "Marker Supplier (manual)",
            "column \"Marker Supplier (manual)\"",
        )?,
        description: named("Description (on JV)", "column \"Description (on JV)\"")?,
        considered: find(
            &|text| text.starts_with("Considered as"),
            "column \"Considered as\"",
        )?,
        agreement: named(
            "status of agreement (categorisation)",
            "column \"status of agreement (categorisation)\"",
        )?,
        excluded: named(
            "Condition to be not considered",
            "column \"Condition to be not considered\"",
        )?,
        source: named("Match Manual Entries", "column \"Match Manual Entries\"")?,
        identifier: named(
            "Identifier (for match only)",
            "column \"Identifier (for match only)\"",
        )?,
        rate: named("x-rate", "column \"x-rate\"")?,
        base,
        percent: named("reached Level in %", "column \"reached Level in %\"")?,
        value: named("value considered (€)", "column \"value considered (€)\"")?,
        status_check: named("Status Check", "column \"Status Check\"")?,
        marker_check: named("Check Marker PV Share", "column \"Check Marker PV Share\"")?,
        country: named("Supplier Country", "column \"Supplier Country\"")?,
        net: [
            named("Nettowert Q1", "column \"Nettowert Q1\"")?,
            named("Nettowert Q2", "column \"Nettowert Q2\"")?,
            named("Nettowert Q3", "column \"Nettowert Q3\"")?,
            named("Nettowert Q4", "column \"Nettowert Q4\"")?,
        ],
        // Two similar letters are in use for the "Δ" before it.
        open: find(
            &|text| text.ends_with("Invoiced (curr.) Total"),
            "column \"Δ Invoiced (curr.) Total\"",
        )?,
        service_check: named("Check Service", "column \"Check Service\"")?,
        discount_in: named("Discount in € / %", "column \"Discount in € / %\"")?,
        levels,
    };
    let conditions = (head + 1..=last_row)
        .filter_map(|row| condition(grid, &columns, row))
        .collect();
    Ok((columns, conditions))
}

fn condition(grid: &impl Grid, columns: &Columns, row: u32) -> Option<Condition> {
    let text = |column| text(grid, row, column);
    let number = |column| number(&grid.content(row, column).value);
    let (id, supplier) = (text(columns.id), text(columns.supplier));
    if !is_condition(&id, &supplier) {
        return None;
    }
    let agreement = text(columns.agreement);
    Some(Condition {
        row,
        id,
        supplier,
        key: text(columns.key).to_lowercase(),
        description: text(columns.description),
        service: text(columns.considered) == "Service",
        active: is_active(&agreement, &text(columns.excluded)),
        agreement,
        source: text(columns.source),
        identifier: text(columns.identifier),
        rate: number(columns.rate).filter(|rate| *rate > Decimal::ZERO),
        base: grid.content(row, columns.base).value,
        percent: number(columns.percent),
        value: grid.content(row, columns.value).value,
        net: columns.net.into_iter().filter_map(number).sum(),
        open: number(columns.open).unwrap_or_default(),
    })
}

/// A value's number.
pub(crate) fn number(value: &Value) -> Option<Decimal> {
    match value {
        Value::Number(number) => Some(*number),
        _ => None,
    }
}

/// True if a value counts as 0.
pub(super) fn is_zero(value: &Value) -> bool {
    match value {
        Value::Empty => true,
        Value::Number(number) => number.is_zero(),
        Value::Text(text) => text.trim().is_empty(),
        Value::Error(_) | Value::Other => false,
    }
}
