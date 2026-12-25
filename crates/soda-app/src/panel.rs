//! What the pages with a table and a panel share.

use gpui_kit::{
    App, ClickEvent, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable,
        button::Button,
        h_flex,
        input::{Input, InputState},
        v_flex,
    },
    div, px,
};
use soda_core::Quarter;
use soda_store::Accepted;

use crate::{findings::Standing, text};

/// A table with a panel about the selected row next to it.
pub(crate) fn beside(table: impl IntoElement, id: &'static str, panel: Div, cx: &App) -> Div {
    h_flex()
        .flex_1()
        .min_h_0()
        .gap_3()
        .items_start()
        .child(div().h_full().flex_1().min_w_0().child(table))
        .child(
            div()
                .id(id)
                .h_full()
                .w(px(480.))
                .flex_none()
                .overflow_y_scroll()
                .border_1()
                .border_color(cx.theme().border)
                .rounded(cx.theme().radius)
                .child(panel),
        )
}

/// A name with its value on the right.
pub(crate) fn line(name: impl Into<String>, value: String) -> Div {
    h_flex()
        .gap_3()
        .items_start()
        .child(div().w_40().flex_none().child(name.into()))
        .child(div().flex_1().min_w_0().text_right().child(value))
}

/// Where the user accepts something with a reason or takes that back.
pub(crate) fn decision(
    standing: Standing<'_>,
    quarter: Quarter,
    reason: &Entity<InputState>,
    accept: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    undo: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let on = |old: &Accepted| {
        let (quarter, day) = (text::quarter(old.quarter), text::day(old.day));
        format!("Accepted for {quarter} on {day}")
    };
    let note = match standing {
        Standing::Accepted(old) => {
            return v_flex()
                .gap_2()
                .child(div().text_color(cx.theme().muted_foreground).child(on(old)))
                .child(old.reason.clone())
                .child(
                    h_flex().child(Button::new("accept-undo").label("Take back").on_click(undo)),
                );
        }
        Standing::New => None,
        Standing::Before(old) => Some(on(old)),
        Standing::Worse(old) => Some(format!("{}, but it got worse since", on(old))),
    };
    let empty = reason.read(cx).value().trim().is_empty();
    v_flex()
        .gap_2()
        .children(note.map(|note| {
            div()
                .id("accept-returned")
                .test_support()
                .text_color(cx.theme().warning)
                .child(note)
        }))
        .child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .id("accept-reason")
                        .test_support()
                        .flex_1()
                        .child(Input::new(reason)),
                )
                .child(
                    Button::new("accept-save")
                        .label(format!("Accept for {}", text::quarter(quarter)))
                        .disabled(empty)
                        .on_click(accept),
                ),
        )
}
