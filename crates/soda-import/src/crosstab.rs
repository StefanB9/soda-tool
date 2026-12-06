//! Crosstab layouts: one column per month to the right of the key columns.

use soda_core::Month;

use crate::{
    Cell, ImportError, Sheet,
    header::{Column, Header, filter_value, same_label},
};

const YEAR_FILTER: [&str; 1] = ["Calendar year"];

/// A column holding one month's figures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MonthColumn {
    /// The column index.
    pub(crate) column: usize,
    /// The month its figures belong to.
    pub(crate) month: Month,
    /// The measure label above it, such as "Amount in local currency".
    pub(crate) measure: Option<String>,
}

/// The month columns right of the key columns. Month labels are posting
/// periods 1 to 12 (the year then comes from the "Calendar Year" filter) or
/// `MM.YYYY`; the first row above the header holding any is the month row.
pub(crate) fn month_columns(
    sheet: &Sheet,
    header: &Header,
    keys: &[Column],
) -> Result<Vec<MonthColumn>, ImportError> {
    let first = keys
        .iter()
        .filter_map(|key| header.position(key))
        .max()
        .map_or(0, |last| last + 1);
    let year = filter_value(sheet, &YEAR_FILTER)
        .and_then(|cell| cell.decimal().ok().flatten())
        .and_then(|year| i16::try_from(year).ok());
    for row in 0..=header.row() {
        let labelled: Vec<(usize, Result<Month, ()>)> = sheet
            .row(row)
            .iter()
            .enumerate()
            .skip(first)
            .filter_map(|(column, cell)| month_label(cell, year).map(|month| (column, month)))
            .collect();
        // A row of bare periods without a known year may be decoration above
        // the real month labels: keep looking, and fail only if none follow.
        if labelled.is_empty() || labelled.iter().all(|(_, month)| month.is_err()) {
            continue;
        }
        return labelled
            .into_iter()
            .map(|(column, month)| {
                let month = month.map_err(|()| ImportError::NoYear {
                    sheet: sheet.name().to_owned(),
                })?;
                Ok(MonthColumn {
                    column,
                    month,
                    measure: measure(sheet, row + 1..=header.row(), column),
                })
            })
            .collect();
    }
    let bare_periods = (0..=header.row()).any(|row| {
        sheet
            .row(row)
            .iter()
            .skip(first)
            .any(|cell| month_label(cell, year).is_some())
    });
    Err(if bare_periods {
        ImportError::NoYear {
            sheet: sheet.name().to_owned(),
        }
    } else {
        ImportError::NoMonthColumns {
            sheet: sheet.name().to_owned(),
        }
    })
}

/// A month label: `Some(Err(()))` for a bare period when no year is known,
/// `None` for anything that is not a month label.
pub(crate) fn month_label(cell: &Cell, year: Option<i16>) -> Option<Result<Month, ()>> {
    if let Some(text) = cell.text()
        && let Some((month, label_year)) = text.split_once('.')
        && month.len() == 2
        && label_year.len() == 4
    {
        let month = Month::new(label_year.parse().ok()?, month.parse().ok()?).ok()?;
        return Some(Ok(month));
    }
    let period = cell.decimal().ok().flatten()?;
    if !period.fract().is_zero() {
        return None;
    }
    let period = i8::try_from(period)
        .ok()
        .filter(|period| (1..=12).contains(period))?;
    Some(
        year.ok_or(())
            .and_then(|year| Month::new(year, period).map_err(|_| ())),
    )
}

/// The first label in `rows` of `column` that is not a unit.
fn measure(sheet: &Sheet, rows: std::ops::RangeInclusive<usize>, column: usize) -> Option<String> {
    rows.filter_map(|row| sheet.cell(row, column).text())
        .find(|text| !(text.len() <= 3 && text.bytes().all(|byte| byte.is_ascii_uppercase())))
        .filter(|text| !same_label(text, "Filter"))
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use soda_core::Month;

    use super::*;
    use crate::{
        Cell, ImportError, Sheet,
        header::{Column, find_header},
        test_support::{n, t},
    };

    const VENDOR: Column = Column::required("Vendor", &[]);
    const ORG: Column = Column::required("Purch. Org.", &[]);
    const KEYS: [Column; 2] = [VENDOR, ORG];

    fn columns(rows: Vec<Vec<Cell>>) -> Result<Vec<MonthColumn>, ImportError> {
        let sheet = Sheet::from_rows("Cube", rows);
        let header = find_header(&sheet, &KEYS)?;
        month_columns(&sheet, &header, &KEYS)
    }

    fn month(year: i16, month: i8) -> Result<Month> {
        Ok(Month::new(year, month)?)
    }

    #[test]
    fn test_month_columns_take_posting_periods_and_the_filter_year() -> Result<()> {
        let found = columns(vec![
            vec![
                t("Filter"),
                t(""),
                t(""),
                t(""),
                t(""),
                t("Posting period"),
                n(1.0),
                n(2.0),
            ],
            vec![
                t("Calendar Year"),
                n(2026.0),
                t(""),
                t(""),
                t(""),
                t(""),
                t("Amount in local currency"),
                t("Amount in local currency"),
            ],
            vec![
                t("Company code"),
                t("1000"),
                t(""),
                t("Vendor"),
                t("Purch. Org."),
                t(""),
                t("EUR"),
                t("EUR"),
            ],
        ])?;
        assert_eq!(
            found,
            vec![
                MonthColumn {
                    column: 6,
                    month: month(2026, 1)?,
                    measure: Some("Amount in local currency".to_owned()),
                },
                MonthColumn {
                    column: 7,
                    month: month(2026, 2)?,
                    measure: Some("Amount in local currency".to_owned()),
                },
            ]
        );
        Ok(())
    }

    #[test]
    fn test_month_columns_read_month_year_labels_without_a_filter() -> Result<()> {
        let found = columns(vec![
            vec![t(""), t(""), t("01.2026"), t("12.2025")],
            vec![t("Vendor"), t("Purch. Org."), t("PC"), t("PC")],
        ])?;
        let months: Vec<(usize, Month)> = found.iter().map(|c| (c.column, c.month)).collect();
        assert_eq!(months, vec![(2, month(2026, 1)?), (3, month(2025, 12)?)]);
        assert!(found.iter().all(|c| c.measure.is_none()));
        Ok(())
    }

    #[test]
    fn test_month_columns_prefer_labelled_months_below_bare_periods() -> Result<()> {
        let found = columns(vec![
            vec![t(""), t(""), n(1.0), n(2.0)],
            vec![t(""), t(""), t("01.2026"), t("02.2026")],
            vec![t("Vendor"), t("Purch. Org."), t("PC"), t("PC")],
        ])?;
        let months: Vec<(usize, Month)> = found.iter().map(|c| (c.column, c.month)).collect();
        assert_eq!(months, vec![(2, month(2026, 1)?), (3, month(2026, 2)?)]);
        Ok(())
    }

    #[test]
    fn test_month_columns_ignore_cells_left_of_the_keys() -> Result<()> {
        let found = columns(vec![
            vec![n(3.0), t(""), t("01.2026")],
            vec![t("Vendor"), t("Purch. Org."), t("")],
        ])?;
        assert_eq!(found.len(), 1);
        Ok(())
    }

    #[test]
    fn test_month_columns_need_a_year_for_bare_periods() -> Result<()> {
        match columns(vec![
            vec![t(""), t(""), n(1.0)],
            vec![t("Vendor"), t("Purch. Org."), t("EUR")],
        ]) {
            Err(ImportError::NoYear { sheet }) => assert_eq!(sheet, "Cube"),
            other => bail!("expected NoYear, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_month_columns_report_a_sheet_without_months() -> Result<()> {
        match columns(vec![vec![t("Vendor"), t("Purch. Org."), t("Total")]]) {
            Err(ImportError::NoMonthColumns { sheet }) => assert_eq!(sheet, "Cube"),
            other => bail!("expected NoMonthColumns, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_month_label_shapes() -> Result<()> {
        assert_eq!(
            month_label(&n(12.0), Some(2026)),
            Some(Ok(month(2026, 12)?))
        );
        assert_eq!(month_label(&t("7"), Some(2026)), Some(Ok(month(2026, 7)?)));
        assert_eq!(month_label(&t("03.2026"), None), Some(Ok(month(2026, 3)?)));
        assert_eq!(month_label(&n(1.0), None), Some(Err(())));
        for cell in [n(13.0), n(1.5), t("Total"), t("13.2026"), Cell::Empty] {
            assert_eq!(month_label(&cell, Some(2026)), None, "{cell:?}");
        }
        Ok(())
    }
}
