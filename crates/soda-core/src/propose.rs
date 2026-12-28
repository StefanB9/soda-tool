//! Compares a row with the query and proposes its new figure.

use rust_decimal::Decimal;

use crate::{
    amount::AmountFormula,
    quarter::Quarter,
    query::QueryResult,
    rates::Rates,
    row::{AutoshipRow, Figure},
    rule::Rule,
    same_amount,
};

/// The currency of the query's amounts.
const QUERY_CURRENCY: &str = "EUR";

/// What to write into the quarter's cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewFigure {
    /// The amount itself.
    Number(Decimal),
    /// A formula around the amount.
    Formula {
        /// The formula without its leading "=".
        text: String,
        /// The formula it replaces, exactly as it stands in the cell.
        replaces: Option<String>,
    },
}

/// Why the user has to enter the figure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByHand {
    /// The amount is split between two currencies, and the cell has no
    /// formula for it yet.
    Split,
    /// The cell holds something the app must not replace.
    Protected,
    /// The workbook has no rates for the row's currency and quarter.
    NoRates,
}

/// How a row compares with the query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The query has nothing for the row's rule.
    NotInQuery,
    /// The query covers the quarter but has nothing for the row, and the cell
    /// is empty. A 0 can be written if the user says there were no sales.
    NoSales(NewFigure),
    /// The cell already holds the query's amount.
    Same,
    /// The cell is empty and can be filled.
    Fill(NewFigure),
    /// The cell holds something else; the user decides.
    Differs(NewFigure),
    /// The user has to enter the figure.
    ByHand(ByHand),
}

/// An earlier quarter whose figure is no longer the query's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drift {
    /// The quarter.
    pub quarter: Quarter,
    /// The amount in the workbook.
    pub current: Decimal,
    /// The query's amount; `None` if it has none.
    pub query: Option<Decimal>,
}

/// The result for one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// The query's amount for the quarter.
    pub amount: Option<Decimal>,
    /// How the cell compares with it.
    pub status: Status,
    /// The amount of the quarter before, if it is in the same year.
    pub previous: Option<Decimal>,
    /// Months of the quarter without a rate, if the figure needs one.
    pub missing_rates: Vec<u8>,
    /// Earlier quarters that differ from the query.
    pub drifts: Vec<Drift>,
    /// Quarters up to this one with a plain number where the row's currency
    /// needs a conversion.
    pub unconverted: Vec<Quarter>,
}

/// Compares `row` with the query for `quarter`.
pub fn propose(
    row: &AutoshipRow,
    rule: &Rule,
    query: &QueryResult,
    rates: &Rates,
    quarter: Quarter,
) -> Proposal {
    let amount = query.total(rule, quarter);
    let foreign = row.currency != QUERY_CURRENCY;
    let split = row.is_split();
    let quarter_rates = rates
        .get(&row.currency, quarter)
        .filter(|_| foreign && !split);
    let status = match amount {
        None => without_sales(row, query, quarter),
        Some(amount) => {
            let new = if split {
                Err(ByHand::Split)
            } else if !foreign {
                Ok(NewFigure::Number(amount))
            } else if let Some(rates) = quarter_rates {
                Ok(NewFigure::Formula {
                    text: AmountFormula::converted(amount, &rates.cells),
                    replaces: None,
                })
            } else {
                Err(ByHand::NoRates)
            };
            compare(row.figure(quarter), amount, new)
        }
    };
    let needs_conversion = |quarter: &Quarter| {
        foreign
            && !split
            && matches!(row.figure(*quarter), Figure::Number(number) if !number.is_zero())
    };
    Proposal {
        amount,
        status,
        previous: previous(row, quarter),
        missing_rates: quarter_rates.map_or_else(Vec::new, |rates| rates.missing.clone()),
        drifts: drifts(row, rule, query, quarter),
        unconverted: quarter
            .earlier_in_year()
            .chain([quarter])
            .filter(needs_conversion)
            .collect(),
    }
}

/// What the cell of a row that no rule fits can get: a 0, if it is empty and
/// the query covers the quarter.
pub fn propose_none(row: &AutoshipRow, query: &QueryResult, quarter: Quarter) -> Option<Proposal> {
    let status = without_sales(row, query, quarter);
    matches!(status, Status::NoSales(_)).then(|| Proposal {
        amount: None,
        status,
        previous: previous(row, quarter),
        missing_rates: Vec::new(),
        drifts: Vec::new(),
        unconverted: Vec::new(),
    })
}

/// The amount of the quarter before, if it is in the same year.
fn previous(row: &AutoshipRow, quarter: Quarter) -> Option<Decimal> {
    let before = quarter.earlier_in_year().last()?;
    row.figure(before).amount()
}

/// How the cell compares with a query that has nothing for the row.
fn without_sales(row: &AutoshipRow, query: &QueryResult, quarter: Quarter) -> Status {
    // A query for other quarters says nothing about this one.
    if !query.covers(quarter) {
        return Status::NotInQuery;
    }
    match row.figure(quarter) {
        Figure::Empty => Status::NoSales(NewFigure::Number(Decimal::ZERO)),
        Figure::Number(number) if number.is_zero() => Status::Same,
        _ => Status::NotInQuery,
    }
}

/// Compares the cell with the query's amount; `new` is what an empty cell
/// would get.
fn compare(current: &Figure, amount: Decimal, new: Result<NewFigure, ByHand>) -> Status {
    match (current, new) {
        (Figure::Protected, _) => Status::ByHand(ByHand::Protected),
        (
            Figure::Amount(AmountFormula::Split {
                amount: old,
                share,
                text,
            }),
            _,
        ) => {
            if same_amount(*old, amount) {
                return Status::Same;
            }
            Status::Differs(NewFigure::Formula {
                text: AmountFormula::with_share(amount, share),
                replaces: Some(text.clone()),
            })
        }
        (_, Err(reason)) => Status::ByHand(reason),
        (Figure::Empty, Ok(new)) => Status::Fill(new),
        (Figure::Number(old), Ok(NewFigure::Number(_))) if same_amount(*old, amount) => {
            Status::Same
        }
        (Figure::Number(_), Ok(new)) => Status::Differs(new),
        // A conversion does not belong in a row kept in the query's currency.
        (Figure::Amount(_), Ok(NewFigure::Number(_))) => Status::ByHand(ByHand::Protected),
        (Figure::Amount(old), Ok(NewFigure::Formula { text, .. })) => {
            // The rates have to be this quarter's as well.
            let rates = |text: &str| {
                text.split_once('*')
                    .map(|(_, rates)| rates.replace('$', ""))
            };
            if same_amount(old.amount(), amount) && rates(old.text()) == rates(&text) {
                return Status::Same;
            }
            Status::Differs(NewFigure::Formula {
                text,
                replaces: Some(old.text().to_owned()),
            })
        }
    }
}

/// The earlier quarters whose figure is not the query's.
fn drifts(row: &AutoshipRow, rule: &Rule, query: &QueryResult, quarter: Quarter) -> Vec<Drift> {
    quarter
        .earlier_in_year()
        .filter_map(|quarter| {
            let current = row.figure(quarter).amount()?;
            let query = query.total(rule, quarter);
            let same = same_amount(current, query.unwrap_or_default());
            (!same).then_some(Drift {
                quarter,
                current,
                query,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;
    use crate::{
        layout::test_support::Cells,
        query::test_support::query,
        row::RowKey,
        rule::{MatchKey, PriceBasis},
    };

    /// "" is empty, "=" starts a formula, "?" is protected.
    fn figure(text: &str) -> Result<Figure> {
        Ok(match text {
            "" => Figure::Empty,
            "?" => Figure::Protected,
            _ => match text.strip_prefix('=') {
                Some(formula) => {
                    Figure::Amount(AmountFormula::parse(formula).context("no amount formula")?)
                }
                None => Figure::Number(text.parse()?),
            },
        })
    }

    /// Proposes the third quarter: the query has 100, 200 and 300.
    fn third(currency: &str, figures: [&str; 3]) -> Result<Proposal> {
        proposed(currency, figures, "ACME")
    }

    fn proposed(currency: &str, figures: [&str; 3], manufacturer: &str) -> Result<Proposal> {
        let [q1, q2, q3] = figures;
        let row = AutoshipRow {
            row: 7,
            key: RowKey {
                supplier_id: "1".to_owned(),
                description: "Autoship - Sales Price".to_owned(),
            },
            supplier: "Acme".to_owned(),
            currency: currency.to_owned(),
            figures: [figure(q1)?, figure(q2)?, figure(q3)?, Figure::Empty],
        };
        let rule = Rule {
            key: MatchKey::Manufacturer(manufacturer.to_owned()),
            basis: PriceBasis::Sales,
        };
        let query = query(&[
            "ACME,ACME,1,100,,",
            "ACME,ACME,2,200,,",
            "ACME,ACME,3,300,,",
        ])?;
        // July to September 2026; September has no rate yet.
        let rates = Cells::new(
            1,
            &[
                &["Values", "46204", "46235", "46266"],
                &["Average of USD", "1.1", "1.2", ""],
            ],
        );
        let quarter = Quarter::new(2026, 3).context("Q3")?;
        Ok(propose(
            &row,
            &rule,
            &query,
            &Rates::read(&rates, "Info")?,
            quarter,
        ))
    }

    fn formula(text: &str, replaces: Option<&str>) -> NewFigure {
        NewFigure::Formula {
            text: text.to_owned(),
            replaces: replaces.map(str::to_owned),
        }
    }

    const SHARE: &str = "(J2/(J2+J3))";
    const CONVERTED: &str = "300*AVERAGE(Info!$B$2:$D$2)";

    #[test]
    fn test_propose_fills_compares_and_never_overwrites_silently() -> Result<()> {
        let number = NewFigure::Number(300.into());
        assert_eq!(
            third("EUR", ["", "", ""])?.status,
            Status::Fill(number.clone())
        );
        assert_eq!(third("EUR", ["", "", "300.01"])?.status, Status::Same);
        assert_eq!(
            third("EUR", ["", "", "300.02"])?.status,
            Status::Differs(number)
        );
        assert_eq!(
            third("EUR", ["", "", "?"])?.status,
            Status::ByHand(ByHand::Protected)
        );
        assert_eq!(
            third("EUR", ["", "", &format!("={CONVERTED}")])?.status,
            Status::ByHand(ByHand::Protected),
            "no conversion belongs in this row"
        );
        Ok(())
    }

    #[test]
    fn test_propose_reports_what_the_query_lacks() -> Result<()> {
        let proposal = proposed("EUR", ["5", "", ""], "OTHER")?;
        assert_eq!(
            (proposal.amount, proposal.status),
            (None, Status::NoSales(NewFigure::Number(0.into())))
        );
        let status =
            |third| Ok::<_, anyhow::Error>(proposed("USD", ["", "", third], "OTHER")?.status);
        assert_eq!(status("0")?, Status::Same, "it was checked");
        assert_eq!(status("7")?, Status::NotInQuery);
        assert_eq!(status("?")?, Status::NotInQuery);
        assert_eq!(
            proposal.drifts,
            [Drift {
                quarter: Quarter::new(2026, 1).context("Q1")?,
                current: 5.into(),
                query: None,
            }]
        );
        Ok(())
    }

    #[test]
    fn test_propose_none_needs_an_empty_cell_and_a_covered_quarter() -> Result<()> {
        let row = |third| {
            Ok::<_, anyhow::Error>(AutoshipRow {
                row: 7,
                key: RowKey {
                    supplier_id: "1".to_owned(),
                    description: "Autoship".to_owned(),
                },
                supplier: "Elm".to_owned(),
                currency: "EUR".to_owned(),
                figures: [Figure::Empty, figure("5")?, figure(third)?, Figure::Empty],
            })
        };
        let query = query(&["ACME,ACME,3,300,,"])?;
        let quarter = |number| Quarter::new(2026, number).context("a quarter");
        let found = propose_none(&row("")?, &query, quarter(3)?).context("a proposal")?;
        assert_eq!(found.status, Status::NoSales(NewFigure::Number(0.into())));
        assert_eq!((found.amount, found.previous), (None, Some(5.into())));
        assert_eq!(propose_none(&row("7")?, &query, quarter(3)?), None);
        assert_eq!(
            propose_none(&row("")?, &query, quarter(4)?),
            None,
            "the query has no lines for that quarter"
        );
        Ok(())
    }

    #[test]
    fn test_propose_converts_other_currencies() -> Result<()> {
        let proposal = third("USD", ["", "", ""])?;
        assert_eq!(proposal.status, Status::Fill(formula(CONVERTED, None)));
        assert_eq!(proposal.missing_rates, [9]);
        assert_eq!(
            third("USD", ["", "", "=300*AVERAGE(Info!B2:D2)"])?.status,
            Status::Same
        );
        let old = "299*AVERAGE(Info!$B$2:$D$2)";
        assert_eq!(
            third("USD", ["", "", &format!("={old}")])?.status,
            Status::Differs(formula(CONVERTED, Some(old)))
        );
        let wrong_quarter = "300*AVERAGE(Info!$A$2:$C$2)";
        assert_eq!(
            third("USD", ["", "", &format!("={wrong_quarter}")])?.status,
            Status::Differs(formula(CONVERTED, Some(wrong_quarter)))
        );
        assert_eq!(
            third("PLN", ["", "", ""])?.status,
            Status::ByHand(ByHand::NoRates)
        );
        Ok(())
    }

    #[test]
    fn test_propose_flags_numbers_that_need_a_conversion() -> Result<()> {
        let proposal = third("USD", ["100", "0", "300"])?;
        assert_eq!(proposal.status, Status::Differs(formula(CONVERTED, None)));
        let quarters: Vec<_> = proposal.unconverted.iter().map(|q| q.number()).collect();
        assert_eq!(quarters, [1, 3]);
        assert_eq!(third("EUR", ["100", "", ""])?.unconverted, []);
        Ok(())
    }

    #[test]
    fn test_propose_keeps_the_share_of_a_split_total() -> Result<()> {
        let split = |amount: &str| format!("={amount}*{SHARE}");
        let old = format!("299*{SHARE}");
        for currency in ["EUR", "USD"] {
            assert_eq!(
                third(currency, ["", "", &split("299")])?.status,
                Status::Differs(formula(&format!("300*{SHARE}"), Some(&old)))
            );
            assert_eq!(
                third(currency, ["", "", &split("300")])?.status,
                Status::Same
            );
            for current in ["", "5"] {
                assert_eq!(
                    third(currency, ["", &split("200"), current])?.status,
                    Status::ByHand(ByHand::Split)
                );
            }
        }
        Ok(())
    }

    #[test]
    fn test_propose_compares_earlier_quarters_only() -> Result<()> {
        let proposal = third("EUR", ["101", "200", "999"])?;
        assert_eq!(proposal.previous, Some(200.into()));
        assert_eq!(
            proposal.drifts,
            [Drift {
                quarter: Quarter::new(2026, 1).context("Q1")?,
                current: 101.into(),
                query: Some(100.into()),
            }]
        );
        Ok(())
    }
}
