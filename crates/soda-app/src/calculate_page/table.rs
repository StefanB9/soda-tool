//! The table of conditions.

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
use soda_core::Calculated;

use crate::{
    calculation::{CalculationList, CalculationTab, words::reason},
    findings::Standing,
    text,
};

/// The columns with their widths; the third to fifth are amounts.
const COLUMNS: [(&str, f32); 7] = [
    ("Condition", 100.),
    ("Supplier", 150.),
    ("Excel in €", 115.),
    ("App in €", 115.),
    ("Difference in €", 125.),
    ("Likely reason", 220.),
    ("", 130.),
];

/// The conditions and which of them are shown.
pub(super) struct Conditions {
    pub(super) list: CalculationList,
    tab: CalculationTab,
    /// Positions in the list and the texts of their columns.
    lines: Vec<(usize, [SharedString; COLUMNS.len()])>,
}

impl Conditions {
    pub(super) fn new(list: CalculationList) -> Self {
        let mut conditions = Self {
            list,
            tab: CalculationTab::Different,
            lines: Vec::new(),
        };
        conditions.refresh();
        conditions
    }

    pub(super) fn tab(&self) -> CalculationTab {
        self.tab
    }

    pub(super) fn set_tab(&mut self, tab: CalculationTab) {
        self.tab = tab;
        self.refresh();
    }

    /// The position of the condition shown at `place`.
    pub(super) fn at(&self, place: usize) -> Option<usize> {
        self.lines.get(place).map(|(index, _)| *index)
    }

    /// Looks again which conditions belong in the list.
    pub(super) fn refresh(&mut self) {
        self.lines = self
            .list
            .shown(self.tab)
            .into_iter()
            .filter_map(|index| Some((index, self.texts(self.list.get(index)?))))
            .collect();
    }

    fn texts(&self, condition: &Calculated) -> [SharedString; COLUMNS.len()] {
        let app = condition.app.as_ref().ok().and_then(|app| app.value);
        let state = match self.list.standing(condition) {
            Standing::Before(_) if condition.differs() => "Accepted before",
            Standing::Worse(_) => "Got worse",
            _ => "",
        };
        [
            condition.id.clone().into(),
            condition.supplier.clone().into(),
            text::amount_or_dash(condition.excel.value).into(),
            text::amount_or_dash(app).into(),
            condition
                .effect()
                .map_or_else(String::new, text::amount)
                .into(),
            reason(condition).into(),
            state.into(),
        ]
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        self.lines
            .get(place)
            .and_then(|(_, texts)| texts.get(column).cloned())
            .unwrap_or_default()
    }
}

impl TableDelegate for Conditions {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.lines.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let (name, width) = COLUMNS.get(column).copied().unwrap_or_default();
        let built = Column::new(column.to_string(), name).width(width);
        if matches!(column, 2..=4) {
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
            .id("calculate-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child("Nothing in this list")
    }
}
