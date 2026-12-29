//! A ticket's key that opens the ticket in the browser.

use gpui_kit::{
    AnyElement, ElementId, InteractiveElement, IntoElement, ParentElement, Styled,
    base::TestSupportExt, component::link::Link, div,
};
use soda_core::{EntryCell, TicketLinks};

/// The key as a link; a plain text if the workbook has no address for it.
pub(crate) fn ticket_link(id: impl Into<ElementId>, key: &str, links: &TicketLinks) -> AnyElement {
    let key = key.to_owned();
    match links.url(&key) {
        Some(url) => opens(id, key, url),
        None => div().child(key).into_any_element(),
    }
}

/// A text that opens an address.
pub(crate) fn opens(id: impl Into<ElementId>, text: String, url: String) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .flex_none()
        .child(Link::new("open").href(url).child(text))
        .into_any_element()
}

/// What a cell will hold, or "empty".
pub(crate) fn new_value(id: impl Into<ElementId>, cell: EntryCell) -> AnyElement {
    match cell {
        EntryCell::Link { text, url } => opens(id, text, url),
        EntryCell::Empty => div().child("empty").into_any_element(),
        cell => div().child(cell.to_string()).into_any_element(),
    }
}
