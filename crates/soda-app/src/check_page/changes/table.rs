//! The table of changes.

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
use soda_core::Snapshot;

use crate::{
    changes::{Changes, summary, title},
    text,
};

/// The changes and their texts, line by line.
pub(super) struct Differences {
    pub(super) changes: Changes,
    lines: Vec<[SharedString; 4]>,
}

impl Differences {
    pub(super) fn new(changes: Changes) -> Self {
        Self {
            changes,
            lines: Vec::new(),
        }
    }

    /// Compares with another copy; without one nothing is listed.
    pub(super) fn compare(&mut self, old: Option<&Snapshot>) {
        self.changes.compare(old);
        self.lines = self
            .changes
            .differences()
            .iter()
            .map(|difference| {
                let earlier = if difference.earlier_quarter {
                    "Earlier quarter"
                } else {
                    ""
                };
                [
                    title(difference).into(),
                    summary(difference).into(),
                    difference
                        .effect
                        .map_or_else(String::new, text::amount)
                        .into(),
                    earlier.into(),
                ]
            })
            .collect();
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        self.lines
            .get(place)
            .and_then(|line| line.get(column).cloned())
            .unwrap_or_default()
    }
}

impl TableDelegate for Differences {
    fn columns_count(&self, _: &App) -> usize {
        4
    }

    fn rows_count(&self, _: &App) -> usize {
        self.lines.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let (name, width) = match column {
            0 => ("What", 400.),
            1 => ("Change", 230.),
            2 => ("Effect in €", 120.),
            _ => ("", 130.),
        };
        let built = Column::new(column.to_string(), name).width(width);
        if column == 2 {
            built.text_right()
        } else {
            built
        }
    }

    fn render_td(
        &mut self,
        place: usize,
        column: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let text = self.text(place, column);
        match column {
            0 => div()
                .id(("change-row", place))
                .test_support()
                .w_full()
                .truncate()
                .child(text)
                .into_any_element(),
            1 | 2 => div().w_full().truncate().child(text).into_any_element(),
            _ => h_flex()
                .when(!text.is_empty(), |cell| {
                    cell.child(Tag::warning().outline().child(text))
                })
                .into_any_element(),
        }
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
            .id("changes-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child("No key figure is different")
    }
}
