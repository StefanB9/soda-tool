//! What is known about the selected report or supplier.

use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Selectable,
        button::{Button, ButtonVariants},
        h_flex,
        input::Input,
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{ReportPeriod, ReportStep, ReportingSupplier, Rhythm};

use super::{ReportItem, ReportingPage, table::rhythm_text};
use crate::{
    panel::line,
    reporting::{ReportLine, period_text},
    text,
};

/// The steps with their button's names.
const STEPS: [(ReportStep, &str, &str); 4] = [
    (ReportStep::Missing, "reporting-missing", "Missing"),
    (ReportStep::Requested, "reporting-requested", "Requested"),
    (ReportStep::Arrived, "reporting-arrived", "Arrived"),
    (ReportStep::Entered, "reporting-entered", "Entered"),
];

impl ReportingPage {
    pub(super) fn panel(&self, cx: &Context<Self>) -> Div {
        match &self.selected {
            Some(ReportItem::Report(supplier, period)) => {
                self.report(&self.list(cx).line(supplier, *period), cx)
            }
            Some(ReportItem::Sender(name)) => self.sender(name, cx),
            None => div()
                .p_4()
                .text_color(cx.theme().muted_foreground)
                .child("Select a line to change it."),
        }
    }

    fn report(&self, report: &ReportLine<'_>, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let status = &report.status;
        let steps = STEPS.into_iter().map(|(step, id, name)| {
            Button::new(id)
                .label(name)
                .selected(report.step == step)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_step(step, window, cx);
                }))
        });
        let days = STEPS
            .into_iter()
            .filter_map(|(step, _, name)| Some(line(name, text::day(status.day(step)?))));
        let is_from_workbook = report.step == ReportStep::Entered && status.entered.is_none();
        let from_workbook = is_from_workbook.then(|| {
            div()
                .text_color(muted)
                .child("The workbook has figures in every row, so it counts as entered.")
        });
        v_flex()
            .p_4()
            .gap_3()
            .child(div().text_base().child(format!(
                "{}, {}",
                report.supplier,
                period_text(report.period)
            )))
            .child(h_flex().gap_2().children(steps))
            .children(from_workbook)
            .child(v_flex().gap_1().children(days))
            .child(
                div()
                    .id("reporting-note")
                    .test_support()
                    .child(Input::new(&self.note)),
            )
            .children(
                report
                    .own
                    .map(|own| Self::rows(own, Some(report.period), cx)),
            )
    }

    /// The rows of the manual figures that a supplier's reports fill.
    fn rows(own: &ReportingSupplier, period: Option<ReportPeriod>, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let rows = own.rows.iter().map(|row| {
            let quarters = (1..=4).zip(row.entered).filter(|(_, entered)| *entered);
            let quarters: Vec<String> = quarters.map(|(number, _)| format!("Q{number}")).collect();
            let quarters = if quarters.is_empty() {
                "empty".to_owned()
            } else {
                quarters.join(", ")
            };
            line(format!("Row {}, {quarters}", row.row), row.name.clone())
        });
        let hint = if own.rows.is_empty() {
            "\"Manual Entries\" has no row for its conditions"
        } else {
            "Rows in \"Manual Entries\" and their quarters with figures; 0 counts"
        };
        let is_month = period.is_some_and(|period| own.entered(period).is_none());
        let month = is_month.then(|| {
            div()
                .text_color(muted)
                .child("The workbook only shows quarters, so say yourself when a month is entered.")
        });
        v_flex()
            .gap_1()
            .pt_3()
            .border_t_1()
            .border_color(border)
            .child(div().text_color(muted).child(hint))
            .children(month)
            .children(rows)
    }

    fn sender(&self, name: &str, cx: &Context<Self>) -> Div {
        let sender = self.list(cx).sender(name);
        let choices = [
            ("reporting-monthly", Some(Rhythm::Monthly)),
            ("reporting-quarterly", Some(Rhythm::Quarterly)),
            ("reporting-yearly", Some(Rhythm::Yearly)),
            ("reporting-never", None),
        ];
        let choices = choices.map(|(id, rhythm)| {
            let name = name.to_owned();
            let is_new = sender.is_new;
            Button::new(id)
                .label(rhythm_text(rhythm))
                .selected(!is_new && sender.rhythm == rhythm)
                .when(
                    is_new && rhythm == Some(Rhythm::Quarterly),
                    ButtonVariants::primary,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_rhythm(&name, rhythm, cx);
                }))
        });
        v_flex()
            .p_4()
            .gap_3()
            .child(div().text_base().child(name.to_owned()))
            .child("How often does it send a report?")
            .child(h_flex().gap_2().children(choices))
            .children(
                sender
                    .own
                    .map(|own| line("Active conditions", own.conditions.to_string())),
            )
            .children(sender.own.map(|own| Self::rows(own, None, cx)))
    }
}
