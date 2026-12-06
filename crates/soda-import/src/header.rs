//! Finding a source's columns by their header names.

use crate::{Cell, ImportError, Sheet};

/// How many rows from the top are searched for the header row.
pub(crate) const SEARCH_ROWS: usize = 40;

/// Row labels BI puts on subtotal and total rows, which must not be counted.
const TOTAL_LABELS: [&str; 2] = ["result", "overall result"];

/// A column a source reads, known by a main name and aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Column {
    name: &'static str,
    aliases: &'static [&'static str],
    required: bool,
}

impl Column {
    /// A column the header row must have.
    pub(crate) const fn required(name: &'static str, aliases: &'static [&'static str]) -> Self {
        Self {
            name,
            aliases,
            required: true,
        }
    }

    /// A column read when present.
    pub(crate) const fn optional(name: &'static str, aliases: &'static [&'static str]) -> Self {
        Self {
            name,
            aliases,
            required: false,
        }
    }

    /// Whether the header row must have the column.
    pub(crate) fn is_required(&self) -> bool {
        self.required
    }

    /// The main name, used in messages.
    pub(crate) fn name(&self) -> &'static str {
        self.name
    }

    fn is_named(&self, label: &str) -> bool {
        same_label(label, self.name) || self.aliases.iter().any(|alias| same_label(label, alias))
    }
}

/// Where a sheet's header row is and which column holds what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Header {
    row: usize,
    positions: Vec<(Column, usize)>,
}

impl Header {
    /// The header row's index.
    pub(crate) fn row(&self) -> usize {
        self.row
    }

    /// The column index holding `column`, if the header has it.
    pub(crate) fn position(&self, column: &Column) -> Option<usize> {
        self.positions
            .iter()
            .find(|(found, _)| found == column)
            .map(|&(_, position)| position)
    }

    /// The cell of `column` in `row`; empty when the header lacks the column.
    pub(crate) fn cell<'a>(&self, sheet: &'a Sheet, row: usize, column: &Column) -> &'a Cell {
        self.position(column)
            .map_or(&Cell::Empty, |position| sheet.cell(row, position))
    }

    /// The rows below the header that hold data: blank rows, repeated header
    /// rows, total rows and, before the first data row, unit rows (`EUR`, `PC`)
    /// are skipped. Below the first data row a short capital code is data, such
    /// as a country.
    pub(crate) fn data_rows(&self, sheet: &Sheet, columns: &[Column]) -> Vec<usize> {
        let mut rows = Vec::with_capacity(sheet.height().saturating_sub(self.row + 1));
        for row in self.row + 1..sheet.height() {
            let cells: Vec<&Cell> = self
                .positions
                .iter()
                .map(|&(_, position)| sheet.cell(row, position))
                .collect();
            let blank = cells.iter().all(|cell| cell.text().is_none());
            let repeated = cells.iter().any(|cell| {
                cell.text()
                    .is_some_and(|text| columns.iter().any(|column| column.is_named(&text)))
            });
            let units = rows.is_empty()
                && cells
                    .iter()
                    .all(|cell| cell.text().is_none_or(|text| is_unit(&text)));
            let total = sheet.row(row).iter().any(|cell| {
                cell.text()
                    .is_some_and(|text| TOTAL_LABELS.iter().any(|label| same_label(&text, label)))
            });
            if !(blank || repeated || units || total) {
                rows.push(row);
            }
        }
        rows
    }
}

/// The first row within the top rows that names every required column.
pub(crate) fn find_header(sheet: &Sheet, columns: &[Column]) -> Result<Header, ImportError> {
    for row in 0..sheet.height().min(SEARCH_ROWS) {
        let block = filter_block(sheet);
        let labels: Vec<Option<String>> = sheet
            .row(row)
            .iter()
            .enumerate()
            .map(|(column, cell)| {
                if in_filter_block(block, row, column) {
                    None
                } else {
                    cell.text()
                }
            })
            .collect();
        let position = |column: &Column| {
            labels
                .iter()
                .position(|label| label.as_deref().is_some_and(|label| column.is_named(label)))
        };
        let positions: Vec<(Column, usize)> = columns
            .iter()
            .filter_map(|column| position(column).map(|found| (*column, found)))
            .collect();
        let complete = columns
            .iter()
            .filter(|column| column.required)
            .all(|column| positions.iter().any(|(found, _)| found == column));
        if complete {
            return Ok(Header { row, positions });
        }
    }
    Err(ImportError::NoHeaderRow {
        sheet: sheet.name().to_owned(),
        expected: columns
            .iter()
            .filter(|column| column.required)
            .map(Column::name)
            .collect(),
    })
}

/// Where BI's filter block starts: the cell labelled `Filter`. Filter labels
/// sit in its column from there down, their values in the next column.
fn filter_block(sheet: &Sheet) -> Option<(usize, usize)> {
    (0..sheet.height().min(SEARCH_ROWS)).find_map(|row| {
        sheet
            .row(row)
            .iter()
            .position(|cell| cell.text().is_some_and(|text| same_label(&text, "Filter")))
            .map(|column| (row, column))
    })
}

fn in_filter_block(block: Option<(usize, usize)>, row: usize, column: usize) -> bool {
    block.is_some_and(|(top, left)| row >= top && (column == left || column == left + 1))
}

/// The value of a BI filter labelled by any of `labels`, such as the year a
/// crosstab covers.
pub(crate) fn filter_value<'a>(sheet: &'a Sheet, labels: &[&str]) -> Option<&'a Cell> {
    let (top, left) = filter_block(sheet)?;
    (top..sheet.height()).find_map(|row| {
        let label = sheet.cell(row, left).text()?;
        labels
            .iter()
            .any(|wanted| same_label(&label, wanted))
            .then(|| sheet.cell(row, left + 1))
    })
}

/// Whether two labels are equal ignoring case and runs of whitespace.
pub(crate) fn same_label(left: &str, right: &str) -> bool {
    let words = |text: &str| {
        text.split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
    };
    words(left) == words(right)
}

/// A unit label as BI prints below headers: up to three capital letters.
fn is_unit(text: &str) -> bool {
    (1..=3).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;

    use super::*;
    use crate::{
        Cell, ImportError, Sheet,
        test_support::{n, property, t},
    };

    const VENDOR: Column = Column::required("Vendor", &[]);
    const ORG: Column = Column::required("Purch. Org.", &["Purchase Organization"]);
    const NOTE: Column = Column::optional("Note", &[]);
    const COLUMNS: [Column; 3] = [VENDOR, ORG, NOTE];

    fn grid(rows: Vec<Vec<Cell>>) -> Sheet {
        Sheet::from_rows("Data", rows)
    }

    #[test]
    fn test_find_header_locates_columns_below_filter_blocks() -> Result<()> {
        let sheet = grid(vec![
            vec![t("User"), t("Reporting")],
            vec![],
            vec![t("Filter"), t(""), t("Vendor"), t("Purch. Org.")],
        ]);
        let header = find_header(&sheet, &COLUMNS)?;
        assert_eq!(header.row(), 2);
        assert_eq!(header.position(&VENDOR), Some(2));
        assert_eq!(header.position(&ORG), Some(3));
        assert_eq!(header.position(&NOTE), None);
        Ok(())
    }

    #[test]
    fn test_find_header_accepts_aliases_case_and_spacing() -> Result<()> {
        let sheet = grid(vec![vec![t(" purchase   ORGANIZATION "), t("VENDOR")]]);
        let header = find_header(&sheet, &COLUMNS)?;
        assert_eq!(header.position(&ORG), Some(0));
        assert_eq!(header.position(&VENDOR), Some(1));
        Ok(())
    }

    #[test]
    fn test_find_header_takes_the_first_occurrence_in_the_row() -> Result<()> {
        let sheet = grid(vec![vec![t("Vendor"), t("Purch. Org."), t("Vendor")]]);
        assert_eq!(find_header(&sheet, &COLUMNS)?.position(&VENDOR), Some(0));
        Ok(())
    }

    #[test]
    fn test_find_header_names_the_required_columns_when_missing() -> Result<()> {
        let sheet = grid(vec![vec![t("Vendor")], vec![t("Purch. Org.")]]);
        match find_header(&sheet, &COLUMNS) {
            Err(ImportError::NoHeaderRow { sheet, expected }) => {
                assert_eq!(sheet, "Data");
                assert_eq!(expected, vec!["Vendor", "Purch. Org."]);
            }
            other => bail!("expected NoHeaderRow, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_find_header_searches_only_the_top_rows() {
        let mut rows = vec![vec![]; SEARCH_ROWS];
        rows.push(vec![t("Vendor"), t("Purch. Org.")]);
        assert!(matches!(
            find_header(&grid(rows), &COLUMNS),
            Err(ImportError::NoHeaderRow { .. })
        ));
    }

    #[test]
    fn test_header_cell_reads_a_located_column() -> Result<()> {
        let sheet = grid(vec![
            vec![t("Vendor"), t("Purch. Org.")],
            vec![n(200_004.0), t("ORG1")],
        ]);
        let header = find_header(&sheet, &COLUMNS)?;
        assert_eq!(header.cell(&sheet, 1, &ORG), &t("ORG1"));
        assert_eq!(header.cell(&sheet, 1, &NOTE), &Cell::Empty);
        Ok(())
    }

    #[test]
    fn test_data_rows_skip_repeats_units_totals_and_blanks() -> Result<()> {
        let sheet = grid(vec![
            vec![t("Vendor"), t("Purch. Org.")],
            vec![t("Vendor"), t("Purchase Organization")],
            vec![t("EUR"), t("")],
            vec![n(200_004.0), t("ORG1")],
            vec![],
            vec![t("Overall Result"), t("")],
            vec![t("Result"), t("ORG1")],
            vec![n(200_022.0), t("ORG2")],
        ]);
        let header = find_header(&sheet, &COLUMNS)?;
        assert_eq!(header.data_rows(&sheet, &COLUMNS), vec![3, 7]);
        Ok(())
    }

    #[test]
    fn test_find_header_ignores_the_filter_block() -> Result<()> {
        let sheet = grid(vec![
            vec![t("Filter"), t(""), t(""), t("x")],
            vec![
                t("Vendor"),
                t("200004"),
                t(""),
                t("Vendor"),
                t("Purch. Org."),
            ],
        ]);
        let header = find_header(&sheet, &COLUMNS)?;
        assert_eq!(header.position(&VENDOR), Some(3));
        assert_eq!(header.position(&ORG), Some(4));
        Ok(())
    }

    #[test]
    fn test_filter_value_reads_the_cell_beside_its_label() {
        let sheet = grid(vec![
            vec![t("Filter"), t("")],
            vec![t("Calendar Year"), n(2026.0)],
        ]);
        assert_eq!(filter_value(&sheet, &["Calendar year"]), Some(&n(2026.0)));
        assert_eq!(filter_value(&sheet, &["Company code"]), None);
        assert_eq!(
            filter_value(
                &grid(vec![vec![t("Calendar Year"), n(2026.0)]]),
                &["Calendar year"]
            ),
            None
        );
    }
    #[test]
    fn test_data_rows_treat_short_codes_after_the_first_data_row_as_data() -> Result<()> {
        let sheet = grid(vec![
            vec![t("Vendor"), t("Purch. Org.")],
            vec![t("PC"), t("")],
            vec![n(200_004.0), t("DE")],
            vec![t(""), t("AT")],
        ]);
        let header = find_header(&sheet, &COLUMNS)?;
        assert_eq!(header.data_rows(&sheet, &COLUMNS), vec![2, 3]);
        Ok(())
    }

    #[test]
    fn test_label_names_are_compared_normalised() {
        assert!(same_label("  Purch.   ORG. ", "purch. org."));
        assert!(!same_label("Purch Org", "purch. org."));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_find_header_ignores_column_order_and_extra_columns(
            extra_before in 0_usize..4,
            extra_between in 0_usize..4,
            org_first in any::<bool>(),
            blank_rows in 0_usize..10,
        ) {
            property((|| {
                let mut row: Vec<Cell> = (0..extra_before).map(|i| t(&format!("x{i}"))).collect();
                let (first, second) = if org_first { ("Purch. Org.", "Vendor") } else { ("Vendor", "Purch. Org.") };
                row.push(t(first));
                row.extend((0..extra_between).map(|i| t(&format!("y{i}"))));
                row.push(t(second));
                let mut rows = vec![vec![]; blank_rows];
                rows.push(row);
                let header = find_header(&grid(rows), &COLUMNS)?;
                let (first_at, second_at) = (extra_before, extra_before + extra_between + 1);
                let (org_at, vendor_at) = if org_first { (first_at, second_at) } else { (second_at, first_at) };
                anyhow::ensure!(header.row() == blank_rows);
                anyhow::ensure!(header.position(&ORG) == Some(org_at));
                anyhow::ensure!(header.position(&VENDOR) == Some(vendor_at));
                Ok(())
            })())?;
        }
    }
}
