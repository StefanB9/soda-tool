//! Article quantities with nominal weights, for bases measured in tonnes: one
//! quantity column per year, each covering the same date range.

use rust_decimal::Decimal;
use soda_core::{CoreError, Tonnes};

use crate::{
    Cell, CellProblem, ImportError, Sheet,
    cell::parse_number,
    header::{Column, Header},
    reader::Reader,
};

const ARTICLE: Column = Column::required("PhyA - Physical Article", &["Physical Article", "ap_id"]);
const WEIGHT: Column = Column::required("PhyA Weight Nominal", &["article_weight"]);
const KEYS: [Column; 2] = [ARTICLE, WEIGHT];
const QUANTITY: &str = "Quantity";

/// Grams per tonne.
const GRAMS_PER_TONNE: Decimal = Decimal::from_parts(1_000_000, 0, 0, false, 0);

/// One article's quantity sold in one year's share of the import's date range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArticleRow {
    /// The sheet row, as Excel counts.
    pub row: usize,
    /// The article number.
    pub article: String,
    /// The article's name, from the unlabelled column beside its number.
    pub name: Option<String>,
    /// The nominal weight of one piece in grams.
    pub nominal_grams: Decimal,
    /// The year the quantity was sold in.
    pub year: i16,
    /// The pieces sold; negative for returns.
    pub quantity: Decimal,
}

impl ArticleRow {
    /// The weight sold: quantity × nominal weight.
    pub fn tonnes(&self) -> Result<Tonnes, CoreError> {
        self.quantity
            .checked_mul(self.nominal_grams)
            .and_then(|grams| grams.checked_div(GRAMS_PER_TONNE))
            .map(Tonnes::new)
            .ok_or(CoreError::Overflow)
    }
}

/// Reads per-article quantities by year. The year columns are the run of
/// year labels directly right of the key columns; anything further right,
/// such as a second table, is ignored.
pub fn articles(sheet: &Sheet) -> Result<Vec<ArticleRow>, ImportError> {
    let mut reader = Reader::new(sheet, &KEYS)?;
    let years = year_columns(sheet, reader.header());
    if years.is_empty() {
        return Err(ImportError::NoYearColumns {
            sheet: sheet.name().to_owned(),
        });
    }
    let name_column = reader
        .header()
        .position(&ARTICLE)
        .map(|position| position + 1)
        .filter(|&position| sheet.cell(reader.header().row(), position).text().is_none());
    let data_rows = reader.data_rows(&KEYS);
    let mut rows = Vec::with_capacity(data_rows.len() * years.len());
    for row in data_rows {
        let article = reader.text(row, &ARTICLE, Ok);
        let nominal_grams = reader.required(row, &WEIGHT, nominal_grams);
        let (Some(article), Some(nominal_grams)) = (article, nominal_grams) else {
            continue;
        };
        let name = name_column.and_then(|column| sheet.cell(row, column).text());
        for &(column, year) in &years {
            let Some(quantity) = reader.decimal_at(row, column, QUANTITY) else {
                continue;
            };
            rows.push(ArticleRow {
                row: Sheet::excel_row(row),
                article: article.clone(),
                name: name.clone(),
                nominal_grams,
                year,
                quantity,
            });
        }
    }
    reader.finish(rows)
}

/// The columns labelled with a year (1900 to 2100) in the first row above the
/// header that has any, taken as one run from the first such column.
fn year_columns(sheet: &Sheet, header: &Header) -> Vec<(usize, i16)> {
    let first = KEYS
        .iter()
        .filter_map(|key| header.position(key))
        .max()
        .map_or(0, |last| last + 1);
    for row in 0..header.row() {
        let cells = sheet.row(row);
        let Some(start) =
            (first..cells.len()).find(|&column| year(sheet.cell(row, column)).is_some())
        else {
            continue;
        };
        return (start..cells.len())
            .map_while(|column| year(sheet.cell(row, column)).map(|year| (column, year)))
            .collect();
    }
    Vec::new()
}

fn year(cell: &Cell) -> Option<i16> {
    let value = cell.decimal().ok().flatten()?;
    let year = i16::try_from(value).ok()?;
    (value.fract().is_zero() && (1900..=2100).contains(&year)).then_some(year)
}

/// A nominal weight in grams: a number of grams, or text such as `15.000,00 G`
/// or `1,5 KG`.
pub(crate) fn nominal_grams(cell: &Cell) -> Result<Option<Decimal>, CellProblem> {
    if let Cell::Number(_) = cell {
        return cell.decimal();
    }
    let Some(text) = cell.text() else {
        return Ok(None);
    };
    let (number, unit) = text.rsplit_once(' ').unwrap_or((text.as_str(), "G"));
    let factor = match unit.to_uppercase().as_str() {
        "G" => Decimal::ONE,
        "KG" => Decimal::ONE_THOUSAND,
        _ => {
            return Err(CellProblem::Invalid(format!(
                "not a weight in G or KG: {text:?}"
            )));
        }
    };
    let grams = parse_number(number.trim())?;
    grams
        .checked_mul(factor)
        .map(Some)
        .ok_or_else(|| CellProblem::Invalid(format!("weight too large: {text:?}")))
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use rust_decimal::Decimal;

    use super::*;
    use crate::{
        Cell, CellProblem, ImportError, Sheet,
        test_support::{n, t},
    };

    fn sheet(data: Vec<Vec<Cell>>) -> Sheet {
        let mut rows = vec![
            vec![
                t(""),
                t(""),
                t(""),
                t("2025 qty"),
                t("2026 qty"),
                t(""),
                t("2025 kg"),
            ],
            vec![
                t(""),
                t(""),
                t(""),
                t("PrcPosQty"),
                t("PrcPosQty"),
                t("weight"),
            ],
            vec![
                t(""),
                t(""),
                t("SO Date - Year"),
                n(2025.0),
                n(2026.0),
                t(""),
                t(""),
                t(""),
                t("SO Date - Year"),
                n(2026.0),
            ],
            vec![
                t("PhyA - Physical Article"),
                t(""),
                t("PhyA Weight Nominal"),
                t("PC"),
                t("PC"),
                t("gram"),
                t(""),
                t(""),
                t("PhyA - Physical Article"),
                t("PC"),
            ],
            vec![
                t("Overall Result"),
                t(""),
                t(""),
                n(198_687.0),
                n(192_557.0),
            ],
        ];
        rows.extend(data);
        Sheet::from_rows("DnA", rows)
    }

    #[test]
    fn test_articles_read_quantities_per_year() -> Result<()> {
        let rows = articles(&sheet(vec![
            vec![
                t("67455"),
                t("Dry food 15 kg"),
                t("15.000,00 G"),
                n(53.0),
                Cell::Empty,
                n(15_000.0),
            ],
            vec![
                t("84479"),
                t("Snack 150 g"),
                t("150,00 G"),
                n(768.0),
                n(721.0),
                n(150.0),
            ],
        ]))?;
        let summary: Vec<(usize, &str, Decimal, i16, Decimal)> = rows
            .iter()
            .map(|row| {
                (
                    row.row,
                    row.article.as_str(),
                    row.nominal_grams,
                    row.year,
                    row.quantity,
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (6, "67455", Decimal::from(15_000), 2025, Decimal::from(53)),
                (7, "84479", Decimal::from(150), 2025, Decimal::from(768)),
                (7, "84479", Decimal::from(150), 2026, Decimal::from(721)),
            ]
        );
        assert_eq!(
            rows.first().and_then(|row| row.name.clone()),
            Some("Dry food 15 kg".to_owned())
        );
        Ok(())
    }

    #[test]
    fn test_articles_compute_tonnes_from_grams() -> Result<()> {
        let rows = articles(&sheet(vec![vec![
            t("97616"),
            t("Kitten 10 kg"),
            t("10,00 KG"),
            n(2_020.0),
            Cell::Empty,
        ]]))?;
        let row = rows.first().ok_or_else(|| anyhow::anyhow!("no row"))?;
        assert_eq!(row.nominal_grams, Decimal::from(10_000));
        assert_eq!(row.tonnes()?.value(), "20.2".parse::<Decimal>()?);
        Ok(())
    }

    #[test]
    fn test_nominal_weight_shapes() -> Result<()> {
        assert_eq!(nominal_grams(&t("2.000,00 G"))?, Some(Decimal::from(2_000)));
        assert_eq!(nominal_grams(&t("1,5 KG"))?, Some(Decimal::from(1_500)));
        assert_eq!(nominal_grams(&t("400 g"))?, Some(Decimal::from(400)));
        assert_eq!(nominal_grams(&n(250.0))?, Some(Decimal::from(250)));
        assert_eq!(nominal_grams(&Cell::Empty)?, None);
        assert!(matches!(
            nominal_grams(&t("12 L")),
            Err(CellProblem::Invalid(_))
        ));
        assert!(matches!(
            nominal_grams(&t("abc G")),
            Err(CellProblem::NotANumber(_))
        ));
        Ok(())
    }

    #[test]
    fn test_articles_report_unreadable_weights() -> Result<()> {
        let result = articles(&sheet(vec![vec![
            t("1"),
            t("Water"),
            t("12 L"),
            n(1.0),
            n(1.0),
        ]]));
        let Err(ImportError::Rows { problems, .. }) = result else {
            bail!("expected Rows, got {result:?}");
        };
        let found: Vec<(usize, &str)> = problems.iter().map(|p| (p.row, p.column)).collect();
        assert_eq!(found, vec![(6, "PhyA Weight Nominal")]);
        Ok(())
    }

    #[test]
    fn test_articles_need_year_columns() -> Result<()> {
        let rows = vec![
            vec![
                t("PhyA - Physical Article"),
                t(""),
                t("PhyA Weight Nominal"),
                t("PC"),
            ],
            vec![t("1"), t("x"), t("1 G"), n(1.0)],
        ];
        match articles(&Sheet::from_rows("DnA", rows)) {
            Err(ImportError::NoYearColumns { sheet }) => assert_eq!(sheet, "DnA"),
            other => bail!("expected NoYearColumns, got {other:?}"),
        }
        Ok(())
    }
}
