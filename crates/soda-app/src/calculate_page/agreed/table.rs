//! The table of groups and maximums.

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

use crate::calculation::agreed::{Entry, Kind};

/// The columns with their widths.
const COLUMNS: [(&str, f32); 5] = [
    ("Type", 120.),
    ("Supplier", 170.),
    ("Conditions", 230.),
    ("Levels or maximum", 300.),
    ("", 120.),
];

/// The groups and maximums.
pub(super) struct Entries(pub(super) Vec<Entry>);

impl Entries {
    fn text(&self, place: usize, column: usize) -> SharedString {
        let Some(entry) = self.0.get(place) else {
            return SharedString::default();
        };
        match column {
            0 => match entry.kind {
                Kind::Levels => "Shared levels".into(),
                Kind::Maximum => "Maximum".into(),
                Kind::Rate => "Last year's rate".into(),
            },
            1 => entry.supplier.clone().into(),
            2 => entry.form.conditions.clone().into(),
            3 => format!("{}  {}", entry.form.currency, entry.form.amounts).into(),
            _ if entry.id.is_none() && entry.kind == Kind::Rate => "Missing".into(),
            _ if entry.id.is_none() => "Suggested".into(),
            _ => SharedString::default(),
        }
    }
}

impl TableDelegate for Entries {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.0.len()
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
        h_flex().when(!text.is_empty(), |cell| {
            cell.child(Tag::warning().outline().child(text))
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
            .id("agreed-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child("Nothing recorded, and the formulas suggest nothing")
    }
}
