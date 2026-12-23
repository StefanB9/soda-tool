//! Lists of invoices: a header row, then a line per invoice.

use rust_decimal::{Decimal, prelude::ToPrimitive};

use super::{Report, ReportFormat, ReportLine, ReportedVat, amount};
use crate::{
    calendar::date,
    country::Country,
    error::CoreError,
    layout::{Grid, HEADER_ROWS, text},
};

/// Where a list has what; columns are counted from 1.
struct Columns {
    head: u32,
    country: u32,
    month: u32,
    day: u32,
    amount: u32,
    /// The product group, in a list by brand.
    group: Option<u32>,
    /// Domestic or cross-border, in a list by country.
    border: Option<u32>,
    currency: Currency,
}

/// Where the currency stands.
enum Currency {
    /// The amounts' header is the currency.
    Header(String),
    /// A column of its own.
    Column(u32),
}

impl Columns {
    fn find(grid: &impl Grid) -> Option<Self> {
        let (last_row, _) = grid.size();
        (1..=last_row.min(HEADER_ROWS))
            .find_map(|head| Self::by_brand(grid, head).or_else(|| Self::by_country(grid, head)))
    }

    fn by_brand(grid: &impl Grid, head: u32) -> Option<Self> {
        let find = |name| column(grid, head, |text| text == name);
        let group = Some(find("Brand/Equity")?);
        let amount = column(grid, head, |text| {
            text.len() == 3 && text.chars().all(|letter| letter.is_ascii_uppercase())
        })?;
        Some(Self {
            head,
            country: find("CTRY")?,
            month: find("Month")?,
            day: find("Billing Date")?,
            amount,
            group,
            border: None,
            currency: Currency::Header(text(grid, head, amount)),
        })
    }

    fn by_country(grid: &impl Grid, head: u32) -> Option<Self> {
        let find = |name| column(grid, head, |text| text == name);
        Some(Self {
            head,
            country: find("Ship to Country")?,
            month: find("Month")?,
            day: find("Calendar day")?,
            amount: find("Invoiced NIV")?,
            group: None,
            border: Some(find("Domestic/Cross border")?),
            currency: Currency::Column(find("Currency")?),
        })
    }

    /// The seller books a sale by brand as a negative amount.
    fn sign(&self) -> Decimal {
        if self.group.is_some() {
            Decimal::NEGATIVE_ONE
        } else {
            Decimal::ONE
        }
    }
}

fn column(grid: &impl Grid, head: u32, wanted: impl Fn(&str) -> bool) -> Option<u32> {
    (1..=grid.size().1).find(|&column| wanted(&text(grid, head, column)))
}

/// Reads a list of invoices; `None` if the sheet is none.
pub(super) fn read(grid: &impl Grid) -> Result<Option<Report>, CoreError> {
    let Some(columns) = Columns::find(grid) else {
        return Ok(None);
    };
    let mut report = Report {
        format: if columns.group.is_some() {
            ReportFormat::InvoicesByBrand
        } else {
            ReportFormat::InvoicesByCountry
        },
        supplier: None,
        year: 0,
        currency: match &columns.currency {
            Currency::Header(currency) => currency.clone(),
            Currency::Column(column) => text(grid, columns.head + 1, *column),
        },
        lines: Vec::new(),
        stated_total: None,
    };
    for row in columns.head + 1..=grid.size().0 {
        let bad = |reason| CoreError::BadReport { row, reason };
        let place = text(grid, row, columns.country);
        let month = text(grid, row, columns.month);
        if place.is_empty() && month.is_empty() {
            // The list's own total, or an empty row.
            report.stated_total = amount(grid, row, columns.amount).or(report.stated_total);
            continue;
        }
        let month = month
            .parse()
            .ok()
            .filter(|month| (1..=12).contains(month))
            .ok_or_else(|| bad("no month"))?;
        let year = day(&text(grid, row, columns.day)).ok_or_else(|| bad("no date"))?;
        report.year = report.year.max(year);
        if let Currency::Column(column) = columns.currency
            && text(grid, row, column) != report.currency
        {
            return Err(bad("another currency"));
        }
        let amount = amount(grid, row, columns.amount).ok_or_else(|| bad("no amount"))?;
        if amount.is_zero() {
            continue;
        }
        let border = columns.border.map(|column| text(grid, row, column));
        report.lines.push(ReportLine {
            group: columns
                .group
                .map_or_default(|column| text(grid, row, column)),
            country: Country::from_code(&place),
            place,
            month,
            vat: match border.as_deref() {
                Some("Domestic") => ReportedVat::Domestic,
                Some("Crossborder") => ReportedVat::CrossBorder,
                _ => ReportedVat::Unknown,
            },
            amount: amount * columns.sign(),
        });
    }
    Ok(Some(report))
}

/// The year of a date as Excel counts days: from 1899-12-30.
fn day(serial: &str) -> Option<u16> {
    let serial = serial.parse::<Decimal>().ok()?.trunc().to_u32()?;
    date(serial.checked_sub(25_569)?).map(|(year, ..)| year)
}
