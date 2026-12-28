//! Findings in words: what is wrong, why, and what to do.

use soda_core::{Cause, Data, Elsewhere, ErrorReason, Finding};

use crate::text;

/// A finding's texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Words {
    /// What is wrong, on one line.
    pub(crate) title: String,
    /// Why, and what it leads to.
    pub(crate) why: String,
    /// What to do about it.
    pub(crate) advice: String,
}

/// Puts a finding into words.
pub(crate) fn words(finding: &Finding) -> Words {
    let conditions = text::count(finding.members.len(), "condition");
    let (title, why, advice) = match &finding.cause {
        Cause::NoRow {
            supplier,
            identifier,
            elsewhere,
        } => no_row(supplier, identifier, elsewhere.as_ref()),
        Cause::NoBase => (
            format!("{conditions} with a base of 0"),
            "Their supplier or row was found, but it has no purchase volume or figure.".to_owned(),
            "Look for conditions where you expect purchases. If a quarter had none, enter 0 for \
             it in Manual Entries: 0 means checked, an empty cell does not. Or accept this \
             finding."
                .to_owned(),
        ),
        Cause::Error { supplier, reason } => error(supplier, *reason),
        Cause::Service {
            supplier,
            no_country,
        } => {
            let title = format!("{supplier}: service without the full net amount");
            if *no_country {
                (
                    title,
                    "The supplier's country is missing, because Base Data has no such supplier. \
                     Without a country there is no tax rate and no net amount."
                        .to_owned(),
                    "Check that the supplier has the same name in Base Data.".to_owned(),
                )
            } else {
                (
                    title,
                    "The net amounts of the quarters don't add up to the amount to be invoiced."
                        .to_owned(),
                    "Compare the \"Nettowert\" columns with the \"Δ Invoiced\" columns.".to_owned(),
                )
            }
        }
        Cause::SameNumber { .. }
        | Cause::LevelOrder { .. }
        | Cause::SameStart { .. }
        | Cause::HighDiscount { .. } => unusual(&finding.cause, finding.members.len()),
        Cause::Status => (
            format!("Status Check: {conditions}"),
            "The workbook's own check reports that signature, status and \"not considered\" don't \
             fit together."
                .to_owned(),
            "Check the status of the agreement. Old conditions that aren't considered can be \
             accepted."
                .to_owned(),
        ),
        Cause::Marker => (
            format!("Check Marker PV Share: {conditions}"),
            "The figures come from a supplier report, but the mark that uses the report's share \
             per country isn't set."
                .to_owned(),
            "Set \"Marker PV Share from Manual Entries\" to \"yes\", or accept that the quarterly \
             split is used."
                .to_owned(),
        ),
        Cause::Outdated { data, running } => outdated(*data, *running, finding.places.len()),
        Cause::QueryYear { query, year } => (
            format!("The query \"{query}\" reads {year}"),
            format!("It filters on the year {year}, so the sheet it fills shows that year."),
            "In Excel, open Data > Queries & Connections, edit the query and change the year in \
             its filter step."
                .to_owned(),
        ),
        Cause::Period => (
            "The sheets are set to different quarters".to_owned(),
            "Conditions, settings and tax split must be for the same quarter. While the reporting \
             month in Info is in an earlier quarter, the \"value Q…\" columns of later quarters \
             stay 0."
                .to_owned(),
            "Set the same quarter everywhere and let Excel recalculate.".to_owned(),
        ),
        Cause::BrokenChecks => (
            format!(
                "{} no longer work",
                text::count(finding.members.len(), "check")
            ),
            "These checks refer to cells that were deleted, so they can't warn you any more."
                .to_owned(),
            "Repair their formulas above the header, or delete them.".to_owned(),
        ),
        Cause::Errors { sheet } => (
            format!("{sheet}: errors"),
            "The bases and values of the conditions that count show no error from here.".to_owned(),
            "Nothing needs to be done for the conditions.".to_owned(),
        ),
    };
    Words { title, why, advice }
}

/// What, why and advice for entries that are probably typing mistakes.
fn unusual(cause: &Cause, members: usize) -> (String, String, String) {
    let (title, why, advice) = match cause {
        Cause::SameNumber { condition } => (
            format!("{condition}: number used {members} times"),
            "Several conditions that count have this number. The app and SAP tell conditions \
             apart by it, so their amounts can get mixed up.",
            "Give each condition its own number, or mark the old one as not considered.",
        ),
        Cause::LevelOrder { supplier } => (
            format!("{supplier}: levels out of order"),
            "A level starts lower than the one before it, or a higher level has a lower discount.",
            "Compare the levels and discounts of these conditions with the contract.",
        ),
        Cause::SameStart { supplier } => (
            format!("{supplier}: levels with the same start"),
            "Two or more levels start at the same value, so the lower ones have no effect.",
            "Compare the starts with the contract. If they only fill the columns, accept this.",
        ),
        Cause::HighDiscount {
            condition,
            supplier,
            percent,
            before,
        } => {
            let now = text::share(*percent);
            let change = before.map_or_else(
                || format!("new with {now}"),
                |before| format!("{} is now {now}", text::share(before)),
            );
            (
                format!("{condition}, {supplier}: {change}"),
                "A discount above 5% is new or has changed. Excel calculates with it, even if it \
                 is a typing mistake.",
                "Compare it with the contract. Correct it in Excel, or confirm it here.",
            )
        }
        _ => return Default::default(),
    };
    (title, why.to_owned(), advice.to_owned())
}

/// What, why and advice for figures without a row.
fn no_row(
    supplier: &str,
    identifier: &str,
    elsewhere: Option<&Elsewhere>,
) -> (String, String, String) {
    let title = format!("{supplier}: no figures for \"{identifier}\"");
    if let Some(Elsewhere {
        row,
        supplier: other,
    }) = elsewhere
    {
        return (
            title,
            format!(
                "Row {row} of Manual Entries has this description, but for {other}. No condition \
                 uses that row, so the base stays 0."
            ),
            format!(
                "Make the supplier the same in row {row} and in the condition. The effect shown \
                 is the reached percentage of that row's figures."
            ),
        );
    }
    (
        title,
        "Manual Entries has no row with this supplier and description, so the base stays 0."
            .to_owned(),
        "Add the row to Manual Entries, or correct the condition's identifier.".to_owned(),
    )
}

/// The name of data from another file.
pub(crate) fn data_name(data: Data) -> &'static str {
    match data {
        Data::Volumes => "Purchase volumes",
        Data::Estimates => "Estimated purchase volumes",
        Data::Currency => "Volumes in supplier currency",
        Data::Rates => "Exchange rates",
        Data::Split => "VAT split of the quarter",
        Data::SplitYear => "VAT split since January",
        Data::Talks => "Annual talks",
        Data::Growth => "Sales growth",
        Data::Weights => "Weights sold",
    }
}

/// What, why and advice for a sheet that differs from its file.
fn outdated(data: Data, running: bool, places: usize) -> (String, String, String) {
    let name = data_name(data);
    if running {
        return (
            format!("{name}: months after the quarter differ"),
            format!("Figures of months still running that are different in the file: {places}."),
            "Nothing needs to be done for this quarter. The next refresh takes them over."
                .to_owned(),
        );
    }
    let advice = match data {
        Data::Split | Data::SplitYear => {
            "In Excel, refresh the sheet's pivot table and check that its filter covers the right \
             quarters. For the split since January these are all quarters up to the workbook's."
        }
        Data::Growth => {
            "In Excel, refresh the query. If the columns stay away, open the query: a step \
             probably removes them or looks for the names of another year."
        }
        _ => {
            "In Excel, refresh the query and its pivot table, then check the copy again. If it \
             still differs, look at the filters."
        }
    };
    (
        format!("{name}: not as in the file"),
        format!("Figures that are different in the file the sheet is read from: {places}."),
        advice.to_owned(),
    )
}

/// What, why and advice for errors in conditions.
fn error(supplier: &str, reason: ErrorReason) -> (String, String, String) {
    let same_name = "Check that supplier and contractor have the same names there.".to_owned();
    match reason {
        ErrorReason::NotInBase => (
            format!("{supplier}: not in Base Data"),
            "The conditions take their volume from Base Data, which has no such supplier."
                .to_owned(),
            same_name,
        ),
        ErrorReason::NotInEstimates => (
            format!("{supplier}: not in Quarter Estimation"),
            "The conditions take their estimates from Quarter Estimation, which has no such \
             supplier."
                .to_owned(),
            same_name,
        ),
        ErrorReason::Figures(row) => (
            format!("{supplier}: error in Manual Entries"),
            format!("Row {row} of Manual Entries shows an error, and the conditions take it over."),
            format!("Correct the formula in row {row}."),
        ),
        ErrorReason::NoCountry => (
            format!("{supplier}: no country"),
            "Base Data has no country for this supplier. Services need it for their tax rate."
                .to_owned(),
            "Check that the supplier has the same name in Base Data.".to_owned(),
        ),
        ErrorReason::Unknown => (
            format!("{supplier}: conditions with errors"),
            "The app can't tell where the error comes from, so it may change an amount.".to_owned(),
            "Follow the formula of the cells below.".to_owned(),
        ),
    }
}
