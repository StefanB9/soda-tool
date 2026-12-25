//! A calculation in words.

use rust_decimal::Decimal;
use soda_core::{Calculated, Combined, Invoicing, Problem, Step, Taken, Terms, Unit};

use crate::text;

/// One step of a calculation, as the app and Excel have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StepLine {
    /// What it is.
    pub(crate) name: String,
    /// The app's result.
    pub(crate) app: String,
    /// Excel's result.
    pub(crate) excel: String,
}

/// Why the results probably differ, in a few words; "" if they do not.
pub(crate) fn reason(condition: &Calculated) -> String {
    match &condition.app {
        Err(Problem::NoRate(_)) => "No exchange rate".to_owned(),
        Err(Problem::NoVolumes) => "Supplier not in Base Data".to_owned(),
        Err(Problem::VolumeError) => "Its purchases show an error".to_owned(),
        Err(Problem::Unclear { .. }) => "Unclear entry".to_owned(),
        Err(Problem::Partner(_)) => "Another condition is missing".to_owned(),
        Err(Problem::LevelCount) => "Shared levels do not fit".to_owned(),
        Ok(_) if !condition.differs() => String::new(),
        Ok(_) if condition.effect().is_none() => "Excel shows an error".to_owned(),
        Ok(_) if condition.capped => "Maximum reached".to_owned(),
        Ok(_) => condition
            .first_difference()
            .map_or_else(String::new, |step| {
                let name = step_name(step);
                if condition.typed.contains(&step) {
                    let mut letters = name.chars();
                    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
                    let name: String = first.into_iter().chain(letters).collect();
                    format!("{name} typed in by hand")
                } else {
                    format!("Different {name}")
                }
            }),
    }
}

fn step_name(step: Step) -> &'static str {
    match step {
        Step::Estimate => "yearly estimate",
        Step::Base => "base",
        Step::Growth => "growth",
        Step::Level => "level",
        Step::Percent => "percentage",
        Step::Value => "yearly value",
        Step::Quarters => "invoice amounts",
    }
}

/// The column of the conditions sheet that shows a step.
fn column(step: Step) -> &'static str {
    match step {
        Step::Estimate => "PV YE est. (curr.)",
        Step::Base => "Base",
        Step::Growth => "% Growth of PV",
        Step::Level => "Reached Level",
        Step::Percent => "reached Level in %",
        Step::Value => "value considered (€)",
        Step::Quarters => "To be invoiced (curr.)",
    }
}

/// What the reason means and where to look.
pub(crate) fn explanation(condition: &Calculated) -> String {
    let row = condition.row;
    match &condition.app {
        Err(Problem::NoRate(currency)) => {
            format!("\"Info\" has no exchange rate for \"{currency}\".")
        }
        Err(Problem::NoVolumes) => "The supplier is missing from \"Base Data\", so there are no \
                                    purchases to calculate with."
            .to_owned(),
        Err(Problem::VolumeError) => "The purchases this condition needs show an error in \"Base \
                                      Data\" or \"Manual Entries\"."
            .to_owned(),
        Err(Problem::Unclear { column, shows }) => format!(
            "The column \"{column}\" in row {row} of \"Combined - Details\" shows \"{shows}\", \
             which the app does not understand."
        ),
        Err(Problem::Partner(partner)) => format!(
            "It shares its levels or a maximum with {partner}, which does not count in this \
             workbook or cannot be calculated."
        ),
        Err(Problem::LevelCount) => "The recorded levels are not as many as the discounts in the \
                                     workbook. Correct them under \"Groups and maximums\"."
            .to_owned(),
        Ok(_) if !condition.differs() => "The app and Excel agree.".to_owned(),
        Ok(_) if condition.effect().is_none() => format!(
            "Excel shows no amount in row {row} of \"Combined - Details\", but the app can \
             calculate one."
        ),
        Ok(_) if condition.capped => "The recorded maximum is used up, so the app counts less \
                                      than the terms alone would give."
            .to_owned(),
        Ok(_) => condition
            .first_difference()
            .map_or_else(String::new, |step| {
                let name = column(step);
                let place = format!("the column \"{name}\" in row {row} of \"Combined - Details\"");
                if condition.typed.contains(&step) {
                    format!(
                        "Someone typed a figure into {place}, so it no longer follows the rules."
                    )
                } else {
                    format!("The first step that differs is in {place}. Look at its formula.")
                }
            }),
    }
}

/// Every step with both results.
pub(crate) fn steps(condition: &Calculated) -> Vec<StepLine> {
    let app = condition.app.clone().unwrap_or_default();
    let excel = &condition.excel;
    let count = condition.terms.as_ref().map(|terms| terms.levels.len());
    let level = |level: Decimal| {
        let level = level.normalize();
        count.map_or_else(|| level.to_string(), |count| format!("{level} of {count}"))
    };
    let mut lines = Vec::with_capacity(10);
    let mut add = |name: &str,
                   app: Option<Decimal>,
                   excel: Option<Decimal>,
                   show: &dyn Fn(Decimal) -> String| {
        if app.is_some() || excel.is_some() {
            let show = |value: Option<Decimal>| value.map_or_else(|| "–".to_owned(), show);
            lines.push(StepLine {
                name: name.to_owned(),
                app: show(app),
                excel: show(excel),
            });
        }
    };
    add(
        "Expected purchases",
        app.estimate,
        excel.estimate,
        &text::amount,
    );
    add("Base", app.base, excel.base, &text::amount);
    add("Growth", app.growth, excel.growth, &text::share);
    add("Level reached", app.level, excel.level, &level);
    add("Percentage", app.percent, excel.percent, &text::share);
    add("Value in €", app.value, excel.value, &text::amount);
    for (number, (app, excel)) in (1..).zip(app.quarters.into_iter().zip(excel.quarters)) {
        add(&format!("To invoice Q{number}"), app, excel, &text::amount);
    }
    lines
}

/// The condition's terms, one per line.
pub(crate) fn terms(terms: &Terms) -> Vec<String> {
    let mut lines = vec![match terms.invoicing {
        Invoicing::Quarterly => "Invoiced every quarter".to_owned(),
        Invoicing::BiAnnually => "Invoiced in Q2 and Q4".to_owned(),
        Invoicing::Annually => "Invoiced in Q4".to_owned(),
        Invoicing::OneOff(Some(quarter)) => format!("Invoiced once, in Q{quarter}"),
        Invoicing::OneOff(None) => "Invoiced once, but the date is missing".to_owned(),
    }];
    if !terms.signed {
        lines.push("Not signed, so nothing is invoiced yet".to_owned());
    }
    if let Some(agreed) = terms.agreed.map(text::amount) {
        if terms.incremental {
            lines.push(format!("Only purchases above {agreed} count"));
        } else if terms.levels_in == Unit::Percent {
            lines.push(format!("Growth is measured on {agreed}"));
        }
    }
    if let Some(Combined { volume, last_year }) = terms.combined {
        let (volume, last_year) = (text::amount(volume), text::amount(last_year));
        lines.push(format!(
            "Combined purchases: {volume}, last year {last_year}"
        ));
    }
    lines.extend(terms.levels.iter().map(|level| {
        let discount = match terms.discount_in {
            Unit::Percent => text::share(level.discount),
            Unit::Amount => text::amount(level.discount),
        };
        match terms.levels_in {
            Unit::Percent => format!("{discount} from {} growth", text::share(level.from)),
            Unit::Amount => format!("{discount} from {}", text::amount(level.from)),
        }
    }));
    if terms.discount_in == Unit::Percent {
        if terms.interpolated {
            lines.push("The percentage rises evenly between the levels".to_owned());
        }
        if matches!(
            terms.invoicing,
            Invoicing::Quarterly | Invoicing::BiAnnually
        ) {
            let [q1, q2, q3, q4] = terms.volumes.map(text::amount);
            lines.push(format!("Purchases: Q1 {q1}, Q2 {q2}, Q3 {q3}, Q4 {q4}"));
        }
    }
    lines
}

/// What the app did not calculate itself; `None` if there is nothing.
pub(crate) fn taken(condition: &Calculated) -> Option<String> {
    let names: Vec<&str> = condition
        .taken
        .iter()
        .map(|taken| match taken {
            Taken::Growth => "growth",
            Taken::Levels => "levels",
            Taken::Discounts => "discounts",
        })
        .collect();
    (!names.is_empty()).then(|| {
        format!(
            "Taken from Excel, because the workbook calculates them itself: {}.",
            names.join(", ")
        )
    })
}
