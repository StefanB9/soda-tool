//! Which quarters of the manual figures were entered: 0 is a figure, an empty
//! cell is not.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    detail::DetailColumns,
    error::CoreError,
    layout::{Formula, Grid, Value, quarter_header},
    references::rows_used,
};

/// The sheet with the manual figures.
const FIGURES: &str = "Manual Entries";

/// What a quarter of a row holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// A figure, 0 included.
    Entered,
    /// Nothing.
    Empty,
    /// A formula that shows 0 and names these rows.
    From(BTreeSet<u32>),
}

/// The quarters with a figure, by row.
#[derive(Debug, Clone, Default)]
pub(crate) struct Entered(BTreeMap<u32, [State; 4]>);

impl Entered {
    /// Reads the sheet. A quarter's cell often adds up the cells of its
    /// countries and shows 0 if all of them are empty, so those decide. A row
    /// that adds up others is entered if all of them are.
    pub(crate) fn read(grid: &impl Grid) -> Result<Self, CoreError> {
        let (head, first) = quarter_header(grid)?;
        let details = DetailColumns::read(grid)?;
        let mut columns: [Vec<u32>; 4] = Default::default();
        for detail in details.iter() {
            if let Some(list) = columns.get_mut(usize::from(detail.quarter) - 1) {
                list.push(detail.column);
            }
        }
        let states = (head + 1..=grid.size().0)
            .map(|row| (row, states(grid, head, row, first, &columns)))
            .collect();
        Ok(Self(states).resolved())
    }

    /// True for each quarter with a figure.
    pub(crate) fn quarters(&self, row: u32) -> [bool; 4] {
        self.0.get(&row).map_or([false; 4], |states| {
            states.each_ref().map(|state| *state == State::Entered)
        })
    }

    /// Looks up the rows that others name, until nothing changes.
    fn resolved(mut self) -> Self {
        loop {
            let entered: Vec<(u32, usize)> = self
                .0
                .iter()
                .flat_map(|(row, states)| {
                    (0..)
                        .zip(states)
                        .map(move |(quarter, state)| (*row, quarter, state))
                })
                .filter(|(_, quarter, state)| match state {
                    State::From(rows) => {
                        !rows.is_empty() && rows.iter().all(|row| self.is_entered(*row, *quarter))
                    }
                    State::Entered | State::Empty => false,
                })
                .map(|(row, quarter, _)| (row, quarter))
                .collect();
            if entered.is_empty() {
                return self;
            }
            for (row, quarter) in entered {
                if let Some(state) = self.0.get_mut(&row).and_then(|row| row.get_mut(quarter)) {
                    *state = State::Entered;
                }
            }
        }
    }

    fn is_entered(&self, row: u32, quarter: usize) -> bool {
        let state = self.0.get(&row).and_then(|states| states.get(quarter));
        state == Some(&State::Entered)
    }
}

/// The four quarters of a row; the first one is in the column `first`.
fn states(
    grid: &impl Grid,
    head: u32,
    row: u32,
    first: u32,
    details: &[Vec<u32>; 4],
) -> [State; 4] {
    // Formulas shared by several cells have their text in the first one, so
    // the rows they name count for every quarter.
    let mut named = BTreeSet::new();
    let mut note = |formula: Option<Formula>| {
        if let Some(Formula::Own(text)) = formula {
            let rows = rows_used(&text, FIGURES).into_iter();
            named.extend(rows.filter(|used| *used != row && *used > head));
        }
    };
    let mut quarter = 0..4_u32;
    let found = details.each_ref().map(|details| {
        let cell = grid.content(row, first + quarter.next().unwrap_or_default());
        let Some(formula) = cell.formula else {
            return match cell.value {
                Value::Number(_) => State::Entered,
                _ => State::Empty,
            };
        };
        note(Some(formula));
        let mut typed = false;
        for column in details {
            let detail = grid.content(row, *column);
            typed |= detail.formula.is_none() && matches!(detail.value, Value::Number(_));
            note(detail.formula);
        }
        match cell.value {
            _ if typed => State::Entered,
            Value::Number(number) if !number.is_zero() => State::Entered,
            _ => State::From(BTreeSet::new()),
        }
    });
    found.map(|state| match state {
        State::From(_) => State::From(named.clone()),
        other => other,
    })
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, Result};
    use proptest::prelude::*;

    use super::*;
    use crate::layout::{Content, test_support::Cells};

    /// Quarters in B to E, one column per quarter for Germany in F to I, the
    /// last quarter first: four in order are the header of the sums.
    fn sheet(rows: &[[&str; 9]]) -> Cells {
        let mut lines: Vec<&[&str]> = vec![
            &["", "", "", "", "", "DE", "DE", "DE", "DE"],
            &["", "", "", "", "", "Q4", "Q3", "Q2", "Q1"],
            &["Description", "Q1", "Q2", "Q3", "Q4", "0", "0", "0", "0"],
        ];
        let rows: Vec<_> = rows
            .iter()
            .map(|[name, a, b, c, d, q1, q2, q3, q4]| [*name, *a, *b, *c, *d, *q4, *q3, *q2, *q1])
            .collect();
        lines.extend(rows.iter().map(<[_; 9]>::as_slice));
        Cells::new(1, &lines)
    }

    /// Lets a formula show 0; the helper lets them show 1.
    fn shows_zero(cells: &mut Cells, row: u32, columns: impl IntoIterator<Item = u32>) {
        for column in columns {
            if let Some(content) = cells.0.get_mut(&(row, column))
                && content.formula.is_some()
            {
                content.value = Value::Number(0.into());
            }
        }
    }

    #[test]
    fn test_entered_tells_zero_from_empty() -> Result<()> {
        let mut cells = sheet(&[
            ["typed", "0", "5", "", "", "", "", "", ""],
            ["sum", "=X", "=X", "=X", "=X", "0", "", "7", ""],
            ["text", "n/a", "#N/A", "=X", "", "", "", "", ""],
        ]);
        shows_zero(&mut cells, 5, [2, 3, 5]);
        let entered = Entered::read(&cells)?;
        assert_eq!(entered.quarters(4), [true, true, false, false]);
        assert_eq!(entered.quarters(5), [true, false, true, false]);
        assert_eq!(entered.quarters(6), [false, false, true, false]);
        assert_eq!(entered.quarters(99), [false; 4]);
        Ok(())
    }

    #[test]
    fn test_entered_follows_rows_that_add_up_others() -> Result<()> {
        let mut cells = sheet(&[
            // Row 4 adds up rows 5 and 6; row 7 repeats row 4.
            [
                "both",
                "=SUM(F4:F4)",
                "=S",
                "=S",
                "=S",
                "=F5+F6",
                "",
                "",
                "",
            ],
            ["one", "0", "0", "", "", "", "", "", ""],
            ["two", "0", "", "", "", "", "", "", ""],
            ["again", "=B4", "=C4", "=D4", "=E4", "", "", "", ""],
            // Two rows that only name each other.
            ["a", "=B9", "=B9", "=B9", "=B9", "", "", "", ""],
            ["b", "=B8", "=B8", "=B8", "=B8", "", "", "", ""],
        ]);
        for row in [4, 7, 8, 9] {
            shows_zero(&mut cells, row, 2..=9);
        }
        // The formulas of the other quarters are shared.
        for column in 6..=8 {
            let shared = Content {
                value: Value::Number(0.into()),
                formula: Some(Formula::Shared),
            };
            cells.0.insert((4, column), shared);
        }
        let entered = Entered::read(&cells)?;
        assert_eq!(entered.quarters(4), [true, false, false, false]);
        assert_eq!(entered.quarters(7), [true, false, false, false]);
        assert_eq!(entered.quarters(8), [false; 4]);
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_entered_are_the_typed_numbers(
            typed in prop::array::uniform4(prop::option::of(0_u32..3)),
        ) {
            let texts = typed.map(|cell| cell.map_or_else(String::new, |cell| cell.to_string()));
            let [q1, q2, q3, q4] = texts.each_ref().map(String::as_str);
            let mut direct = sheet(&[["", q1, q2, q3, q4, "", "", "", ""]]);
            // The same figures behind sums.
            let sums = sheet(&[["", "=X", "=X", "=X", "=X", q1, q2, q3, q4]]);
            direct.0.extend(sums.0.into_iter().filter_map(|((row, column), mut cell)| {
                if cell.formula.is_some() {
                    let typed = typed.get(usize::try_from(column).ok()? - 2)?;
                    cell.value = Value::Number(typed.unwrap_or_default().into());
                }
                (row == 4).then_some(((5, column), cell))
            }));
            let entered = Entered::read(&direct)
                .context("a sheet")
                .map_err(|error| TestCaseError::fail(error.to_string()))?;
            let expected = typed.map(|cell| cell.is_some());
            prop_assert_eq!(entered.quarters(4), expected);
            prop_assert_eq!(entered.quarters(5), expected);
        }
    }
}
