//! The conditions of a finding, each accepted with a reason of its own.

use std::collections::BTreeSet;

use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, button::Button, checkbox::Checkbox, h_flex, input::Input, v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{Finding, Place};

use super::{CheckPage, MOST_PLACES};
use crate::{findings::Standing, text};

impl CheckPage {
    /// Ticks what most likely comes next: the only open condition.
    pub(super) fn tick_first(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let list = &self.table.read(cx).delegate().list;
        let conditions = list
            .get(index)
            .map_or_else(Vec::new, |finding| list.conditions(finding));
        let single = match conditions.as_slice() {
            [(only, _)] => Some(only),
            [(first, open), (_, next), ..] if !open.is_accepted() && next.is_accepted() => {
                Some(first)
            }
            _ => None,
        };
        let ticked = single.map(|single| (*single).to_owned());
        self.ticked.clear();
        self.set_reason("", window, cx);
        if let Some(condition) = ticked {
            self.tick(&condition, true, window, cx);
        }
    }

    /// Ticks a condition; an empty reason gets the one it had before.
    fn tick(&mut self, condition: &str, ticked: bool, window: &mut Window, cx: &mut Context<Self>) {
        if ticked {
            self.ticked.insert(condition.to_owned());
        } else {
            self.ticked.remove(condition);
        }
        if ticked && self.reason.read(cx).value().trim().is_empty() {
            let list = &self.table.read(cx).delegate().list;
            let old = self
                .selected
                .and_then(|index| list.get(index))
                .map_or_else(Vec::new, |finding| list.conditions(finding))
                .into_iter()
                .find(|(found, _)| *found == condition)
                .and_then(|(_, standing)| Some(standing.accepted()?.reason.clone()));
            if let Some(old) = old {
                self.set_reason(&old, window, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn set_reason(&self, reason: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.reason.update(cx, |input, cx| {
            input.set_value(reason.to_owned(), window, cx);
        });
    }

    fn accept_ticked(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let reason = self.reason.read(cx).value();
        let list = &self.table.read(cx).delegate().list;
        let accepted = list.condition_acceptances(index, &self.ticked, &reason, self.today.day);
        if accepted.is_empty() {
            return;
        }
        let saved = self.store.borrow_mut().accept_all(&accepted);
        self.stay(index, saved, window, cx);
    }

    fn undo_ticked(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let list = &self.table.read(cx).delegate().list;
        let Some(finding) = list.get(index) else {
            return;
        };
        let undone = self.ticked.iter().try_for_each(|condition| {
            let key = finding.member_acceptance(condition).key;
            self.store.borrow().undo_accepted(list.quarter(), &key)
        });
        self.stay(index, undone, window, cx);
    }

    /// Shows what changed, and keeps the finding open while its list has it.
    fn stay(
        &mut self,
        index: usize,
        result: anyhow::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let failed = result.is_err();
        self.changed(result, cx);
        let findings = self.table.read(cx).delegate();
        if !failed && findings.list.shown(findings.tab()).contains(&index) {
            self.select(index, window, cx);
        }
    }

    /// The conditions with their places, and where a reason is given to those
    /// that are ticked.
    pub(super) fn conditions(&self, index: usize, finding: &Finding, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let list = &self.table.read(cx).delegate().list;
        let conditions = list.conditions(finding);
        let open: BTreeSet<String> = conditions
            .iter()
            .filter(|(_, standing)| !standing.is_accepted())
            .take(MOST_PLACES)
            .map(|(condition, _)| (*condition).to_owned())
            .collect();
        let is_done = |condition: &String| !open.contains(condition);
        let can_undo = !self.ticked.is_empty() && self.ticked.iter().all(is_done);
        let empty = self.reason.read(cx).value().trim().is_empty();
        let count = match self.ticked.len() {
            1 => "1 condition".to_owned(),
            count => format!("{count} conditions"),
        };
        let quarter = text::quarter(list.quarter());
        let all = open.clone();
        let buttons = h_flex()
            .gap_2()
            .child(
                Button::new("accept-save")
                    .label(format!("Accept {count} for {quarter}"))
                    .disabled(empty || self.ticked.is_empty())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.accept_ticked(index, window, cx);
                    })),
            )
            .when(can_undo, |line| {
                line.child(Button::new("accept-undo").label("Take back").on_click(
                    cx.listener(move |this, _, window, cx| this.undo_ticked(index, window, cx)),
                ))
            })
            .when(open.len() > 1, |line| {
                line.child(
                    Button::new("accept-all")
                        .label(format!("Tick all {} open", open.len()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.ticked.clone_from(&all);
                            cx.notify();
                        })),
                )
            });
        let more = conditions.len().saturating_sub(MOST_PLACES);
        let lines: Vec<_> = conditions
            .iter()
            .take(MOST_PLACES)
            .enumerate()
            .map(|(number, (condition, standing))| {
                self.condition(number, condition, *standing, finding, cx)
            })
            .collect();
        v_flex()
            .gap_3()
            .child(
                div()
                    .text_color(muted)
                    .child("Tick one or more conditions, then say why they are fine."),
            )
            .child(
                div()
                    .id("accept-reason")
                    .test_support()
                    .child(Input::new(&self.reason)),
            )
            .child(buttons)
            .child(v_flex().gap_3().children(lines))
            .when(more > 0, |panel| panel.child(format!("… and {more} more")))
    }

    fn condition(
        &self,
        number: usize,
        condition: &str,
        standing: Standing<'_>,
        finding: &Finding,
        cx: &Context<Self>,
    ) -> Div {
        let places: Vec<&Place> = finding
            .places
            .iter()
            .filter(|place| place.member == condition)
            .collect();
        let about = places
            .iter()
            .map(|place| place.about.as_str())
            .find(|about| !about.is_empty())
            .unwrap_or(condition);
        let note = standing.accepted().map(|old| {
            let (quarter, day) = (text::quarter(old.quarter), text::day(old.day));
            let accepted = format!("Accepted for {quarter} on {day}: {}", old.reason);
            match standing {
                Standing::Worse(_) => format!("{accepted} · it got worse since"),
                _ => accepted,
            }
        });
        let colour = if standing.is_accepted() {
            cx.theme().muted_foreground
        } else {
            cx.theme().warning
        };
        let name = condition.to_owned();
        v_flex()
            .gap_1()
            .child(
                Checkbox::new(("accept-condition", number))
                    .label(about.to_owned())
                    .checked(self.ticked.contains(condition))
                    .on_change(cx.listener(move |this, ticked: &bool, window, cx| {
                        this.tick(&name, *ticked, window, cx);
                    })),
            )
            .children(places.iter().take(MOST_PLACES).map(|place| {
                div()
                    .pl_6()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{} {}: {}", place.sheet, place.cell, place.shows))
            }))
            .children(note.map(|note| {
                div()
                    .id(("accept-note", number))
                    .test_support()
                    .pl_6()
                    .text_color(colour)
                    .child(note)
            }))
    }
}
