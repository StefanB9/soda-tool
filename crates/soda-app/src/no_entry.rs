//! The buttons that say why a ticket has nothing to enter.

use gpui_kit::{
    App, ClickEvent, Div, ParentElement, Styled, Window,
    component::{Selectable, button::Button, h_flex},
};
use soda_core::NoEntry;

/// A button for each reason; the ids go with [`NoEntry::ALL`].
pub(crate) fn no_entry_buttons<F>(
    ids: [&'static str; 2],
    chosen: Option<NoEntry>,
    choose: impl Fn(NoEntry) -> F,
) -> Div
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let buttons = ids.into_iter().zip(NoEntry::ALL).map(|(id, reason)| {
        Button::new(id)
            .label(reason.text())
            .selected(chosen == Some(reason))
            .on_click(choose(reason))
    });
    h_flex().gap_2().flex_wrap().children(buttons)
}
