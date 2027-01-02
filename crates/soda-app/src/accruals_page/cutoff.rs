//! The last day whose postings count in the closing.

use gpui_kit::{
    App, AppContext, Context, Div, Entity, InteractiveElement, ParentElement, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, h_flex,
        input::{Input, InputState},
    },
    div,
};
use soda_core::{day_text, typed_day};

use super::AccrualsPage;
use crate::{accruals::AccrualList, text};

fn shown(list: &AccrualList) -> String {
    list.cut_off()
        .map_or_else(String::new, |cut_off| day_text(cut_off.day))
}

/// The field with the closing's day.
pub(super) fn input(
    list: &AccrualList,
    window: &mut Window,
    cx: &mut Context<AccrualsPage>,
) -> Entity<InputState> {
    let text = shown(list);
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("31.12.2026")
            .default_value(text)
    })
}

/// What the list after the cut-off is about.
pub(super) fn explanation(list: &AccrualList) -> String {
    list.cut_off().map_or_else(
        || "The workbook does not say when something was posted. Load the SAP postings.".to_owned(),
        |cut_off| {
            format!(
                "Posted after {}, so the books did not have it at the closing, and nothing here \
                 counts. If the workbook lacks a correction, change it there or add an adjustment.",
                text::day(cut_off.day)
            )
        },
    )
}

impl AccrualsPage {
    /// Shows the day of the closing that is shown now.
    pub(super) fn fill_cut_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = shown(self.list(cx));
        self.is_cut_off_wrong = false;
        self.cut_off
            .update(cx, |input, cx| input.set_value(text, window, cx));
    }

    /// Uses what was typed once it is a day; nothing stands for the last day
    /// of the month.
    pub(super) fn change_cut_off(&mut self, cx: &mut Context<Self>) {
        let typed = self.cut_off.read(cx).value().trim().to_owned();
        let list = self.list(cx);
        let month = list.month();
        let (Some((first, suggested)), Some(before)) = (month.days(), list.cut_off()) else {
            return;
        };
        let day = if typed.is_empty() {
            Some(suggested)
        } else {
            // An earlier day would be a typing mistake.
            typed_day(&typed).filter(|day| *day >= first)
        };
        self.is_cut_off_wrong = day.is_none();
        cx.notify();
        if let Some(day) = day.filter(|day| *day != before.day) {
            let chosen = (day != suggested).then_some(day);
            let saved = self.store.borrow().save_cut_off(month, chosen);
            self.message = None;
            self.saved(saved, cx);
        }
    }

    /// Types a day.
    #[cfg(test)]
    pub(crate) fn type_cut_off(
        &mut self,
        text: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cut_off
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.change_cut_off(cx);
    }

    /// The day that counts.
    #[cfg(test)]
    pub(crate) fn cut_off_day(&self, cx: &App) -> u32 {
        self.list(cx).cut_off().map_or(0, |cut_off| cut_off.day)
    }

    /// The field with its name; without postings there is nothing to cut off.
    pub(super) fn cut_off_field(&self, cx: &App) -> Option<Div> {
        self.list(cx).cut_off()?;
        let name = div()
            .text_color(cx.theme().muted_foreground)
            .child("Postings up to");
        let field = div()
            .id("accruals-cut-off")
            .test_support()
            .w_32()
            .child(Input::new(&self.cut_off));
        Some(h_flex().gap_2().child(name).child(field))
    }

    /// What is wrong with the day.
    pub(super) fn cut_off_warning(&self, cx: &App) -> Option<(&'static str, String)> {
        let cut_off = self.list(cx).cut_off()?;
        if self.is_cut_off_wrong {
            let text = "⚠ \"Postings up to\" needs a day of the closing's month or later, such as \
                        30.09.2026";
            return Some(("accruals-cut-off-wrong", text.to_owned()));
        }
        cut_off.is_short().then(|| {
            let (last, day) = (text::day(cut_off.last_posting), text::day(cut_off.day));
            let text = format!("⚠ The SAP postings end on {last}, before {day}");
            ("accruals-short", text)
        })
    }
}
