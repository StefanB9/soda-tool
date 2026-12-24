//! The table of findings.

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
use soda_core::Finding;

use crate::{
    findings::{FindingList, FindingTab, Standing, words::words},
    text,
};

/// A finding's line: its texts and position.
struct Line {
    index: usize,
    title: SharedString,
    count: SharedString,
    effect: SharedString,
    state: Option<&'static str>,
}

/// The findings and which of them are shown.
pub(super) struct Findings {
    pub(super) list: FindingList,
    tab: FindingTab,
    lines: Vec<Line>,
}

impl Findings {
    pub(super) fn new(list: FindingList) -> Self {
        let mut findings = Self {
            list,
            tab: FindingTab::Affects,
            lines: Vec::new(),
        };
        findings.refresh();
        findings
    }

    pub(super) fn tab(&self) -> FindingTab {
        self.tab
    }

    pub(super) fn set_tab(&mut self, tab: FindingTab) {
        self.tab = tab;
        self.refresh();
    }

    /// The position of the finding shown at `place`.
    pub(super) fn at(&self, place: usize) -> Option<usize> {
        self.lines.get(place).map(|line| line.index)
    }

    /// Looks again which findings belong in the list.
    pub(super) fn refresh(&mut self) {
        self.lines = self
            .list
            .shown(self.tab)
            .into_iter()
            .filter_map(|index| Some(self.line(index, self.list.get(index)?)))
            .collect();
    }

    fn line(&self, index: usize, finding: &Finding) -> Line {
        Line {
            index,
            title: words(finding).title.into(),
            count: finding.members.len().to_string().into(),
            effect: finding.effect.map_or_else(String::new, text::amount).into(),
            state: match self.list.standing(finding) {
                Standing::New | Standing::Accepted(_) => None,
                Standing::Before(_) => Some("Accepted before"),
                Standing::Worse(_) => Some("Got worse"),
            },
        }
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        self.lines
            .get(place)
            .and_then(|line| {
                Some(match column {
                    0 => line.title.clone(),
                    1 => line.count.clone(),
                    2 => line.effect.clone(),
                    _ => line.state?.into(),
                })
            })
            .unwrap_or_default()
    }
}

impl TableDelegate for Findings {
    fn columns_count(&self, _: &App) -> usize {
        4
    }

    fn rows_count(&self, _: &App) -> usize {
        self.lines.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let (name, width) = match column {
            0 => ("Finding", 430.),
            1 => ("Places", 70.),
            2 => ("Effect in €", 120.),
            _ => ("", 130.),
        };
        let built = Column::new(column.to_string(), name).width(width);
        if matches!(column, 1 | 2) {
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
        if column < 3 {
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
            .id("check-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child("Nothing in this list")
    }
}
