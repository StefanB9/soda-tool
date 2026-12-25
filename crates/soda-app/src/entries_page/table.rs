//! The table of new conditions and cells to change.

use std::rc::Rc;

use gpui_kit::{
    App, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, h_flex,
        table::{Column, TableDelegate, TableState},
        tag::Tag,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{EntryCell, EntryField};
use soda_store::SavedEntries;

use crate::entries::{EntryItem, EntryList, EntryStatus};

/// The columns with their widths.
const COLUMNS: [(&str, f32); 5] = [
    ("Number", 110.),
    ("Supplier", 150.),
    ("What", 270.),
    ("Value", 210.),
    ("", 170.),
];

/// A line's texts, and whether the user has something to do.
struct Line {
    item: EntryItem,
    texts: [SharedString; COLUMNS.len()],
    is_open: bool,
}

/// The list as the table shows it.
pub(super) struct Lines {
    pub(super) list: Rc<EntryList>,
    lines: Vec<Line>,
}

/// A cell's text; an empty one is named.
fn shown(cell: &EntryCell) -> String {
    match cell {
        EntryCell::Empty => "empty".to_owned(),
        cell => cell.to_string(),
    }
}

impl Lines {
    pub(super) fn new(list: EntryList) -> Self {
        let mut lines = Self {
            list: Rc::new(list),
            lines: Vec::new(),
        };
        lines.refresh();
        lines
    }

    pub(super) fn set_saved(&mut self, saved: SavedEntries) {
        Rc::make_mut(&mut self.list).set_saved(saved);
        self.refresh();
    }

    /// What stands at `place`.
    pub(super) fn at(&self, place: usize) -> Option<EntryItem> {
        self.lines.get(place).map(|line| line.item)
    }

    /// Where an item stands.
    pub(super) fn place(&self, item: EntryItem) -> Option<usize> {
        self.lines.iter().position(|line| line.item == item)
    }

    fn refresh(&mut self) {
        let items = self.list.items().into_iter();
        self.lines = items.filter_map(|item| self.line(item)).collect();
    }

    fn line(&self, item: EntryItem) -> Option<Line> {
        let (texts, is_open) = match item {
            EntryItem::Entry(id) => {
                let entry = self.list.entry(id)?;
                let get = |field| entry.draft.get(field).unwrap_or_default().to_owned();
                let status = self.list.status(entry);
                let state = match status {
                    EntryStatus::Unfinished(problems) => format!("{problems} open"),
                    EntryStatus::Unconfirmed => "To confirm".to_owned(),
                    EntryStatus::Ready => "Confirmed".to_owned(),
                    EntryStatus::Written => "Written".to_owned(),
                    EntryStatus::InWorkbook => "In the workbook".to_owned(),
                };
                let texts = [
                    get(EntryField::Number),
                    get(EntryField::Supplier),
                    get(EntryField::Description),
                    get(EntryField::Grants),
                    state,
                ];
                let is_open = matches!(
                    status,
                    EntryStatus::Unfinished(_) | EntryStatus::Unconfirmed
                );
                (texts, is_open)
            }
            EntryItem::Change(index) => {
                let plan = self.list.change(index)?;
                let change = self.list.resolve(plan);
                let (value, state) = change.map_or_else(
                    || (shown(&plan.new), "Not in the workbook".to_owned()),
                    |change| {
                        let value = format!("{} → {}", shown(&change.old), shown(&change.new));
                        (value, format!("Change row {}", change.row))
                    },
                );
                let texts = [
                    plan.id.clone(),
                    String::new(),
                    plan.header.clone(),
                    value,
                    state,
                ];
                (texts, false)
            }
        };
        Some(Line {
            item,
            texts: texts.map(SharedString::from),
            is_open,
        })
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        self.lines
            .get(place)
            .and_then(|line| line.texts.get(column).cloned())
            .unwrap_or_default()
    }
}

impl TableDelegate for Lines {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.lines.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let (name, width) = COLUMNS.get(column).copied().unwrap_or_default();
        Column::new(column.to_string(), name).width(width)
    }

    fn render_td(
        &mut self,
        place: usize,
        column: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let text = self.text(place, column);
        if column + 1 < COLUMNS.len() {
            return div().w_full().truncate().child(text);
        }
        let is_open = self.lines.get(place).is_some_and(|line| line.is_open);
        let tag = if is_open {
            Tag::warning()
        } else {
            Tag::secondary()
        };
        h_flex().when(!text.is_empty(), |cell| {
            cell.child(tag.outline().child(text))
        })
    }

    fn cell_label(&self, place: usize, column: usize, _: &App) -> Option<SharedString> {
        Some(self.text(place, column))
    }

    fn cell_text(&self, place: usize, column: usize, _: &App) -> String {
        self.text(place, column).to_string()
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        h_flex()
            .id("entries-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child("Nothing has to be entered")
    }
}
