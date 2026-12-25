//! The outputs in words.

use soda_core::{Hold, OutputCondition, OutputItem, OutputKind, Progress};

use crate::text;

/// A file's name.
pub(crate) fn kind(kind: OutputKind) -> &'static str {
    match kind {
        OutputKind::PriceReduction => "Price reduction",
        OutputKind::Service => "Service",
    }
}

/// Why an amount is held back and what to do.
pub(crate) fn hold(hold: Hold) -> String {
    match hold {
        Hold::Error => "The workbook shows an error instead of an amount.".to_owned(),
        Hold::Unconfirmed => "The app and Excel calculate differently. Correct the workbook, or \
                              accept the difference on the Calculate page."
            .to_owned(),
        Hold::Manual => "The workbook says it is invoiced by hand.".to_owned(),
        Hold::NoSapNumber => "The supplier has no SAP number.".to_owned(),
        Hold::Negative => "The amount is below 0.".to_owned(),
        Hold::NothingLeft => {
            "It was invoiced, but nothing is due any more. Ask accounting to cancel it.".to_owned()
        }
        Hold::NoPeriod => "It is not clear which days it is for.".to_owned(),
        Hold::OtherQuarter(quarter) => format!(
            "The workbook's split is not for {}. Load the file that billed it, or set the \
             workbook to that quarter.",
            text::quarter(quarter)
        ),
        Hold::NoSplit => "No split: the workbook does not spread it over accounts. Add the split \
                          there and load the workbook again."
            .to_owned(),
        Hold::Shares(total) => format!(
            "The shares add up to {} instead of 100%.",
            text::share(total)
        ),
    }
}

/// An amount's state in a few words.
pub(crate) fn short(item: &OutputItem) -> &'static str {
    match &item.state {
        Progress::Open(billing) => match (item.invoiced.is_some(), billing.replaces) {
            (_, true) => "Cancel and bill again",
            (true, false) => "Bill the difference",
            (false, false) => "New",
        },
        Progress::Held(hold) => match hold {
            Hold::Error => "Error",
            Hold::Unconfirmed => "Not confirmed",
            Hold::Manual => "By hand",
            Hold::NoSapNumber => "No SAP number",
            Hold::Negative => "Below 0",
            Hold::NothingLeft => "Nothing left",
            Hold::NoPeriod => "No period",
            Hold::OtherQuarter(_) => "Other quarter",
            Hold::NoSplit => "No split",
            Hold::Shares(_) => "Split incomplete",
        },
        Progress::Done => "Invoiced",
    }
}

/// What the user should know before an amount is billed.
pub(crate) fn notes(item: &OutputItem, condition: &OutputCondition) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(files) = item.mismatch {
        notes.push(format!(
            "The files billed {}, but SAP shows {}. SAP counts.",
            text::amount(files),
            text::amount_or_dash(item.invoiced)
        ));
    }
    match &item.state {
        Progress::Held(reason) => notes.push(hold(*reason)),
        Progress::Open(billing) => {
            if let Some(period) = billing.workbook_period {
                notes.push(format!(
                    "The workbook has another period: {}.",
                    days(period)
                ));
            }
            if !billing.split.moved.is_zero() {
                notes.push(format!(
                    "Negative shares of {} were added to the largest share.",
                    text::share(billing.split.moved)
                ));
            }
            if condition.description.chars().count() > 100 {
                notes.push("The description is longer than 100 characters.".to_owned());
            }
        }
        Progress::Done => {}
    }
    notes
}

/// A period, such as "1 Jul 2026 – 30 Sep 2026".
pub(crate) fn days(period: soda_core::Period) -> String {
    format!("{} – {}", text::day(period.from), text::day(period.until))
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;
    use soda_core::Quarter;

    use super::*;

    #[test]
    fn test_hold_names_figures_and_quarters() {
        assert_eq!(
            hold(Hold::Shares(Decimal::new(90, 2))),
            "The shares add up to 90% instead of 100%."
        );
        let first = Quarter::new(2026, 1).map(|quarter| hold(Hold::OtherQuarter(quarter)));
        assert!(first.is_some_and(|text| text.contains("Q1 2026")));
    }
}
