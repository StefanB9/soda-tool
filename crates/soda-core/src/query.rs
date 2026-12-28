//! The result of the autoshipment query, exported as CSV.

use std::collections::{BTreeMap, BTreeSet};

use csv::StringRecord;
use rust_decimal::{Decimal, RoundingStrategy};

use crate::{
    error::CoreError,
    quarter::Quarter,
    rule::{MatchKey, PriceBasis, Rule},
};

/// The totals of one manufacturer, supplier and quarter, by price basis; a
/// total the query could not work out is `None`.
type Totals = [Option<Decimal>; 3];

/// The query's totals.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryResult {
    /// By manufacturer, supplier (both in capitals) and quarter.
    totals: BTreeMap<(String, String, Quarter), Totals>,
}

impl QueryResult {
    /// Reads the CSV text. Columns are found by name: "quarter", one with
    /// "manufacturer", one with "supplier", and one each with "sales",
    /// "list" and "net1".
    pub fn parse(text: &str) -> Result<Self, CoreError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut reader = csv::Reader::from_reader(text.as_bytes());
        let columns = Columns::find(reader.headers().map_err(|error| bad_line(1, &error))?)?;
        let mut totals = BTreeMap::new();
        for record in reader.records() {
            let record = record.map_err(|error| {
                let line = error.position().map_or(0, csv::Position::line);
                bad_line(line, &error)
            })?;
            let line = record.position().map_or(0, csv::Position::line);
            let (key, amounts) = columns
                .read(&record)
                .map_err(|reason| CoreError::BadLine { line, reason })?;
            totals
                .entry(key)
                .and_modify(|sum| *sum = add(*sum, amounts))
                .or_insert(amounts);
        }
        if totals.is_empty() {
            return Err(CoreError::NoLines);
        }
        Ok(Self { totals })
    }

    /// A rule's total for a quarter, rounded to cents; `None` if no line
    /// fits or a total is missing.
    pub fn total(&self, rule: &Rule, quarter: Quarter) -> Option<Decimal> {
        let fits = matcher(&rule.key);
        let sum = self
            .totals
            .iter()
            .filter(|((m, s, q), _)| *q == quarter && fits(m, s))
            .map(|(_, totals)| *totals)
            .reduce(add)?;
        let [sales, list, net1] = sum;
        let total = match rule.basis {
            PriceBasis::Sales => sales,
            PriceBasis::List => list,
            PriceBasis::Net1 => net1,
        }?;
        Some(total.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero))
    }

    /// The manufacturer and supplier pairs that a rule key covers.
    pub(crate) fn pairs_of(&self, key: &MatchKey) -> Vec<(&str, &str)> {
        let fits = matcher(key);
        let mut pairs = self.pairs();
        pairs.retain(|(manufacturer, supplier)| fits(manufacturer, supplier));
        pairs
    }

    /// Every manufacturer and supplier pair, in alphabetical order.
    pub fn pairs(&self) -> Vec<(&str, &str)> {
        let mut pairs: Vec<_> = self
            .totals
            .keys()
            .map(|(manufacturer, supplier, _)| (manufacturer.as_str(), supplier.as_str()))
            .collect();
        pairs.dedup();
        pairs
    }

    /// The quarters the query has lines for, in order.
    pub fn quarters(&self) -> Vec<Quarter> {
        let quarters: BTreeSet<Quarter> = self.totals.keys().map(|(_, _, q)| *q).collect();
        quarters.into_iter().collect()
    }

    /// True if the query has lines for the quarter.
    pub(crate) fn covers(&self, quarter: Quarter) -> bool {
        self.totals.keys().any(|(_, _, found)| *found == quarter)
    }

    /// Every rule key the query allows: manufacturers, then suppliers, then
    /// pairs of both.
    pub fn keys(&self) -> Vec<MatchKey> {
        let pairs = self.pairs();
        let manufacturers: BTreeSet<&str> = pairs.iter().map(|(name, _)| *name).collect();
        let suppliers: BTreeSet<&str> = pairs.iter().map(|(_, name)| *name).collect();
        let mut keys = Vec::with_capacity(manufacturers.len() + suppliers.len() + pairs.len());
        keys.extend(
            manufacturers
                .into_iter()
                .map(|name| MatchKey::Manufacturer(name.to_owned())),
        );
        keys.extend(
            suppliers
                .into_iter()
                .map(|name| MatchKey::Supplier(name.to_owned())),
        );
        keys.extend(
            pairs
                .into_iter()
                .map(|(manufacturer, supplier)| MatchKey::Both {
                    manufacturer: manufacturer.to_owned(),
                    supplier: supplier.to_owned(),
                }),
        );
        keys
    }
}

/// Tells whether a manufacturer and supplier, both in capitals, fit a key.
fn matcher(key: &MatchKey) -> impl Fn(&str, &str) -> bool {
    // The wanted names are changed once, not for every line.
    let capitals = |name: &str| Some(name.trim().to_uppercase());
    let (manufacturer, supplier) = match key {
        MatchKey::Manufacturer(name) => (capitals(name), None),
        MatchKey::Supplier(name) => (None, capitals(name)),
        MatchKey::Both {
            manufacturer,
            supplier,
        } => (capitals(manufacturer), capitals(supplier)),
    };
    let fits = |name: &str, wanted: Option<&str>| wanted.is_none_or(|wanted| wanted == name);
    move |m, s| fits(m, manufacturer.as_deref()) && fits(s, supplier.as_deref())
}

/// Where the query result's columns are.
struct Columns {
    quarter: usize,
    manufacturer: usize,
    supplier: usize,
    amounts: [usize; 3],
}

impl Columns {
    fn find(headers: &StringRecord) -> Result<Self, CoreError> {
        let find = |part: &str, name| {
            headers
                .iter()
                .position(|header| header.to_lowercase().contains(part))
                .ok_or(CoreError::MissingColumn(name))
        };
        Ok(Self {
            quarter: find("quarter", "quarter")?,
            manufacturer: find("manufacturer", "manufacturer")?,
            supplier: find("supplier", "supplier")?,
            amounts: [
                find("sales", "sales price")?,
                find("list", "list price")?,
                find("net1", "net 1 price")?,
            ],
        })
    }

    fn read(&self, record: &StringRecord) -> Result<((String, String, Quarter), Totals), String> {
        let name = |column: usize, what: &str| {
            let name = record.get(column).unwrap_or_default().trim();
            if name.is_empty() {
                Err(format!("no {what}"))
            } else {
                Ok(name.to_uppercase())
            }
        };
        let start = record.get(self.quarter).unwrap_or_default().trim();
        let quarter = quarter_from(start)
            .ok_or_else(|| format!("\"{start}\" is not a quarter's first day"))?;
        let mut totals = [None; 3];
        for (total, column) in totals.iter_mut().zip(self.amounts) {
            let text = record.get(column).unwrap_or_default().trim();
            if !text.is_empty() {
                let amount = text
                    .parse()
                    .map_err(|_| format!("\"{text}\" is not a number"))?;
                *total = Some(amount);
            }
        }
        let key = (
            name(self.manufacturer, "manufacturer")?,
            name(self.supplier, "supplier")?,
            quarter,
        );
        Ok((key, totals))
    }
}

/// Reads a quarter's first day, such as "2026-07-01 00:00:00.000".
fn quarter_from(text: &str) -> Option<Quarter> {
    let date = text.split([' ', 'T']).next()?;
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let quarter = Quarter::of_month(year.parse().ok()?, month.parse().ok()?)?;
    let first: u8 = month.parse().ok()?;
    let is_first_day = day == "01" && parts.next().is_none() && quarter.months()[0] == first;
    is_first_day.then_some(quarter)
}

/// Adds totals; a missing one makes the sum unknown.
fn add(a: Totals, b: Totals) -> Totals {
    let mut sum = [None; 3];
    for ((sum, a), b) in sum.iter_mut().zip(a).zip(b) {
        *sum = a.zip(b).map(|(a, b)| a + b);
    }
    sum
}

fn bad_line(line: u64, error: &csv::Error) -> CoreError {
    CoreError::BadLine {
        line,
        reason: error.to_string(),
    }
}

/// Builds query results for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    /// Lines of "manufacturer,supplier,quarter number,sales,list,net 1".
    pub(crate) fn query(lines: &[&str]) -> Result<QueryResult, CoreError> {
        let mut text = "manufacturer,supplier,quarter,sales,list,net1\n".to_owned();
        for line in lines {
            let mut fields: Vec<_> = line.split(',').map(str::to_owned).collect();
            if let Some(quarter) = fields.get_mut(2) {
                let number: u8 = quarter.parse().unwrap_or(1);
                *quarter = format!("2026-{:02}-01", number * 3 - 2);
            }
            text.push_str(&fields.join(","));
            text.push('\n');
        }
        QueryResult::parse(&text)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};

    use super::*;

    const HEAD: &str = "\"x_manufacturer_c\",\"x_main_supplier_n\",\"quarter\",\"quantity\",\"\
                        sales_price_total\",\"list_price_total\",\"net1_total\"\n";

    fn q(number: u8) -> Result<Quarter> {
        Quarter::new(2026, number).context("a valid quarter")
    }

    fn total(query: &QueryResult, key: MatchKey, basis: PriceBasis) -> Result<Option<Decimal>> {
        Ok(query.total(&Rule { key, basis }, q(3)?))
    }

    #[test]
    fn test_query_adds_up_by_manufacturer_supplier_or_both() -> Result<()> {
        let query = QueryResult::parse(&format!(
            "\u{feff}{HEAD}Acme,ACME,2026-07-01 \
             00:00:00.000,3,10.50000000,11.004,7\r\nACME,\"Agent, Ltd\",2026-07-01 \
             00:00:00.000,1,1.25,2,3\r\nOther,\"Agent, \
             Ltd\",2026-07-01,1,100,200,300\r\nACME,ACME,2026-04-01,1,5,5,5\r\n"
        ))?;
        let manufacturer = MatchKey::Manufacturer("acme".to_owned());
        assert_eq!(
            total(&query, manufacturer.clone(), PriceBasis::Sales)?,
            Some("11.75".parse()?)
        );
        assert_eq!(
            total(&query, manufacturer, PriceBasis::List)?,
            Some("13.00".parse()?),
            "rounded to cents"
        );
        let agent = "Agent, Ltd".to_owned();
        assert_eq!(
            total(&query, MatchKey::Supplier(agent.clone()), PriceBasis::Net1)?,
            Some(303.into())
        );
        let both = MatchKey::Both {
            manufacturer: "ACME".to_owned(),
            supplier: agent,
        };
        assert_eq!(
            total(&query, both, PriceBasis::Sales)?,
            Some("1.25".parse()?)
        );
        assert_eq!(
            query.pairs(),
            [
                ("ACME", "ACME"),
                ("ACME", "AGENT, LTD"),
                ("OTHER", "AGENT, LTD")
            ]
        );
        assert_eq!(query.quarters(), [q(2)?, q(3)?]);
        Ok(())
    }

    #[test]
    fn test_query_never_turns_missing_into_zero() -> Result<()> {
        let query = QueryResult::parse(&format!(
            "{HEAD}A,A,2026-07-01,1,1,,1\nA,B,2026-07-01,1,1,1,1\n"
        ))?;
        let a = || MatchKey::Manufacturer("A".to_owned());
        assert_eq!(total(&query, a(), PriceBasis::List)?, None);
        assert_eq!(total(&query, a(), PriceBasis::Sales)?, Some(2.into()));
        let nobody = MatchKey::Supplier("C".to_owned());
        assert_eq!(total(&query, nobody, PriceBasis::Sales)?, None);
        Ok(())
    }

    #[test]
    fn test_query_reports_what_it_cannot_read() {
        assert_eq!(
            QueryResult::parse(""),
            Err(CoreError::MissingColumn("quarter"))
        );
        assert_eq!(QueryResult::parse(HEAD), Err(CoreError::NoLines));
        assert_eq!(
            QueryResult::parse("quarter,manufacturer,sales,list,net1\n"),
            Err(CoreError::MissingColumn("supplier"))
        );
        for line in [
            "A,A,2026-08-01,1,1,1,1",
            "A,A,Q3,1,1,1,1",
            "A,A,2026-07-01,1,one,1,1",
            "A,A,2026-07-01,1,1,1",
            ",A,2026-07-01,1,1,1,1",
        ] {
            let result = QueryResult::parse(&format!("{HEAD}A,A,2026-07-01,1,1,1,1\n{line}\n"));
            assert!(
                matches!(result, Err(CoreError::BadLine { line: 3, .. })),
                "{line}: {result:?}"
            );
        }
    }
}
