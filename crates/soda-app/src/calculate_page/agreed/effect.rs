//! What an agreement changes, and what to know about it.

use gpui_kit::{
    App, InteractiveElement, IntoElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{ActiveTheme, h_flex, v_flex},
    div,
    prelude::FluentBuilder,
};
use rust_decimal::Decimal;
use soda_core::Calculated;

use super::Editing;
use crate::text;

/// What the user should know about an agreement: missing rates, and what is
/// wrong with Excel's total of the conditions.
pub(super) fn warnings(editing: &Editing) -> Vec<String> {
    let mut warnings: Vec<String> = editing
        .missing_rates
        .iter()
        .map(|currency| {
            format!(
                "Last year's rate of {currency} is not recorded, so this year's is used. Select \
                 \"Last year's rate\" in the list to enter it."
            )
        })
        .collect();
    let Some(total) = &editing.total else {
        return warnings;
    };
    let row = total.row;
    if total.counts {
        warnings.push(format!(
            "The total in row {row} of \"Combined - Details\" counts on top of its conditions, so \
             Excel counts them twice."
        ));
    }
    let combined = editing
        .preview
        .iter()
        .find_map(|condition| condition.terms.as_ref()?.combined);
    if let Some(combined) = combined {
        for (name, app, excel) in [
            ("purchases", combined.volume, total.volume),
            (
                "purchases of last year",
                combined.last_year,
                total.last_year,
            ),
        ] {
            let differs = |excel: Decimal| (app - excel).abs() > Decimal::new(1, 2);
            if excel.is_some_and(differs) {
                let (app, excel) = (text::amount(app), text::amount_or_dash(excel));
                warnings.push(format!(
                    "The combined {name} are {app}, but Excel's total in row {row} shows {excel}."
                ));
            }
        }
    }
    warnings
}

/// What each condition is worth in Excel and with the agreement.
pub(super) fn preview(conditions: &[Calculated], cx: &App) -> impl IntoElement {
    let line = |name: String, excel: String, app: String| {
        h_flex()
            .gap_3()
            .child(div().w_40().flex_none().truncate().child(name))
            .child(div().flex_1().min_w_0().text_right().child(excel))
            .child(div().flex_1().min_w_0().text_right().child(app))
    };
    let head = line(
        "Value in €".to_owned(),
        "Excel".to_owned(),
        "With this".to_owned(),
    );
    let lines = conditions.iter().map(|condition| {
        let app = condition.app.as_ref().ok().and_then(|app| app.value);
        let (excel, app) = (
            text::amount_or_dash(condition.excel.value),
            text::amount_or_dash(app),
        );
        let differs = excel != app;
        line(condition.member(), excel, app)
            .when(differs, |line| line.text_color(cx.theme().warning))
    });
    v_flex()
        .id("agreed-preview")
        .test_support()
        .gap_1()
        .child(head.text_color(cx.theme().muted_foreground))
        .children(lines)
}
