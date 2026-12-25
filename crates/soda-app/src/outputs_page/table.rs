//! The table of amounts.

use gpui_kit::{
    App, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable,
        checkbox::Checkbox,
        h_flex,
        table::{Column, TableDelegate, TableState},
        tag::Tag,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::Progress;

use crate::{
    outputs::{OutputList, OutputTab, words},
    text,
};

/// The columns with their widths after the one with the ticks; the sixth to
/// eighth are amounts.
const COLUMNS: [(&str, f32); 9] = [
    ("Condition", 95.),
    ("Supplier", 150.),
    ("Quarter", 75.),
    ("File", 110.),
    ("Currency", 75.),
    ("Due", 105.),
    ("Invoiced", 105.),
    ("To bill", 105.),
    ("", 150.),
];

/// The amounts and which of them are shown.
pub(super) struct Amounts {
    pub(super) list: OutputList,
    tab: OutputTab,
    search: String,
    /// Positions in the list and the texts of their columns.
    lines: Vec<(usize, [SharedString; COLUMNS.len()])>,
}

impl Amounts {
    pub(super) fn new(list: OutputList) -> Self {
        let mut amounts = Self {
            list,
            tab: OutputTab::Ready,
            search: String::new(),
            lines: Vec::new(),
        };
        amounts.refresh();
        amounts
    }

    pub(super) fn tab(&self) -> OutputTab {
        self.tab
    }

    pub(super) fn set_tab(&mut self, tab: OutputTab) {
        self.tab = tab;
        self.refresh();
    }

    pub(super) fn set_search(&mut self, search: String) {
        self.search = search;
        self.refresh();
    }

    /// The position of the amount shown at `place`.
    pub(super) fn at(&self, place: usize) -> Option<usize> {
        self.lines.get(place).map(|(index, _)| *index)
    }

    /// Looks again which amounts belong in the list.
    pub(super) fn refresh(&mut self) {
        self.lines = self
            .list
            .shown(self.tab, &self.search)
            .into_iter()
            .filter_map(|index| Some((index, self.texts(index)?)))
            .collect();
    }

    fn texts(&self, index: usize) -> Option<[SharedString; COLUMNS.len()]> {
        let (item, condition) = self.list.line(index)?;
        let bill = match &item.state {
            Progress::Open(billing) => text::amount(billing.amount),
            Progress::Held(_) | Progress::Done => String::new(),
        };
        Some([
            condition.id.clone().into(),
            condition.supplier.clone().into(),
            text::quarter(item.quarter).into(),
            words::kind(condition.kind).into(),
            condition.currency.clone().into(),
            text::amount_or_dash(item.due).into(),
            text::amount_or_dash(item.invoiced).into(),
            bill.into(),
            words::short(item).into(),
        ])
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        column
            .checked_sub(1)
            .and_then(|column| self.lines.get(place)?.1.get(column).cloned())
            .unwrap_or_default()
    }
}

impl TableDelegate for Amounts {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len() + 1
    }

    fn rows_count(&self, _: &App) -> usize {
        self.lines.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let known = column
            .checked_sub(1)
            .and_then(|column| COLUMNS.get(column).copied());
        let (name, width) = known.unwrap_or(("", 40.));
        let built = Column::new(column.to_string(), name).width(width);
        if matches!(column, 6..=8) {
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
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let text = self.text(place, column);
        if column == 0 {
            let open = self.at(place).filter(|&index| {
                let line = self.list.line(index);
                line.is_some_and(|(item, _)| matches!(item.state, Progress::Open(_)))
            });
            // As high as a line of text, so that both are level.
            return h_flex().h_5().when_some(open, |cell, index| {
                cell.child(
                    Checkbox::new(("outputs-tick", index))
                        .checked(self.list.is_ticked(index))
                        .disabled(!self.list.can_tick(index))
                        .accessibility_label("Bill this amount")
                        .on_change(cx.listener(move |table, ticked: &bool, _, cx| {
                            table.delegate_mut().list.tick(index, *ticked);
                            cx.notify();
                        })),
                )
            });
        }
        if column < COLUMNS.len() {
            return div().w_full().truncate().child(text);
        }
        let tag = match self.tab {
            OutputTab::Ready | OutputTab::Done => Tag::success(),
            OutputTab::Changed => Tag::info(),
            OutputTab::Held | OutputTab::Mismatch => Tag::warning(),
        };
        h_flex().child(tag.outline().child(text))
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
            .id("outputs-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(if self.search.trim().is_empty() {
                "Nothing in this list"
            } else {
                "Nothing fits the search"
            })
    }
}
