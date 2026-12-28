//! The table of the review.

use gpui_kit::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    Window,
    component::{
        ActiveTheme,
        checkbox::Checkbox,
        h_flex,
        table::{Column, TableDelegate, TableState},
        tag::Tag,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{AutoshipRow, ByHand};

use crate::{
    session::{Line, Session, State, Tab, rule_text},
    text,
};

/// The columns, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    Tick,
    Supplier,
    Description,
    Rule,
    Current,
    New,
    Change,
    State,
}

impl Cell {
    const ALL: [Self; 8] = [
        Self::Tick,
        Self::Supplier,
        Self::Description,
        Self::Rule,
        Self::Current,
        Self::New,
        Self::Change,
        Self::State,
    ];
}

/// The review and which of its rows are shown.
pub(super) struct Rows {
    pub(super) session: Session,
    tab: Tab,
    search: String,
    /// Positions of the rows shown.
    shown: Vec<usize>,
}

impl Rows {
    pub(super) fn new(session: Session) -> Self {
        let mut rows = Self {
            session,
            tab: Tab::ToDo,
            search: String::new(),
            shown: Vec::new(),
        };
        rows.refresh();
        rows
    }

    pub(super) fn tab(&self) -> Tab {
        self.tab
    }

    pub(super) fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.refresh();
    }

    pub(super) fn set_search(&mut self, search: String) {
        self.search = search;
        self.refresh();
    }

    /// The position of the row shown at `place`.
    pub(super) fn at(&self, place: usize) -> Option<usize> {
        self.shown.get(place).copied()
    }

    /// Looks again which rows belong in the list.
    pub(super) fn refresh(&mut self) {
        self.shown = self.session.shown(self.tab, &self.search);
    }

    fn line(&self, place: usize) -> Option<(usize, &AutoshipRow, &Line)> {
        let index = self.at(place)?;
        Some((
            index,
            self.session.rows().get(index)?,
            self.session.lines().get(index)?,
        ))
    }

    fn text(&self, place: usize, column: usize) -> String {
        let (Some((_, row, line)), Some(cell)) = (self.line(place), Cell::ALL.get(column)) else {
            return String::new();
        };
        match cell {
            Cell::Tick => String::new(),
            Cell::Supplier => row.supplier.clone(),
            Cell::Description => row.key.description.clone(),
            Cell::Rule => line.decision.as_ref().map_or_else(String::new, rule_text),
            Cell::Current => {
                let quarter = self.session.quarter();
                text::amount_or_dash(row.figure(quarter).amount())
            }
            Cell::New => {
                let amount = line.proposal.as_ref().and_then(|proposal| proposal.amount);
                let currency = if row.currency == "EUR" || amount.is_none() {
                    String::new()
                } else {
                    format!(" → {}", row.currency)
                };
                if amount.is_none() && line.new_figure().is_some() {
                    return "0, if checked".to_owned();
                }
                format!("{}{currency}", text::amount_or_dash(amount))
            }
            Cell::Change => line.change.map_or_else(|| "–".to_owned(), text::percent),
            Cell::State => state_text(line.state).to_owned(),
        }
    }
}

/// A state in a word or two.
pub(super) fn state_text(state: State) -> &'static str {
    match state {
        State::NoRule => "No rule",
        State::Unconfirmed => "Confirm",
        State::Twice => "Counted twice",
        State::ByHand(ByHand::Split) => "By hand: split",
        State::ByHand(ByHand::Protected) => "By hand: formula",
        State::ByHand(ByHand::NoRates) => "By hand: no rates",
        State::Missing | State::NoSales => "Not in query",
        State::Ready => "Ready",
        State::Differs => "Differs",
        State::Same => "Same",
        State::Skipped => "Don't fill",
    }
}

/// A coloured label for a state.
pub(super) fn state_tag(state: State) -> Tag {
    let tag = match state {
        State::NoRule | State::Twice | State::ByHand(_) | State::Missing | State::NoSales => {
            Tag::warning()
        }
        State::Unconfirmed | State::Differs => Tag::info(),
        State::Ready | State::Same => Tag::success(),
        State::Skipped => Tag::secondary(),
    };
    tag.outline().child(state_text(state))
}

impl TableDelegate for Rows {
    fn columns_count(&self, _: &App) -> usize {
        Cell::ALL.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.shown.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let before = match self.session.quarter().number() {
            1 => "Change".to_owned(),
            number => format!("vs. Q{}", number - 1),
        };
        let (name, width, right) = match Cell::ALL.get(column) {
            Some(Cell::Supplier) => ("Supplier".to_owned(), 170., false),
            Some(Cell::Description) => ("Description".to_owned(), 175., false),
            Some(Cell::Rule) => ("Rule".to_owned(), 230., false),
            Some(Cell::Current) => ("In the workbook".to_owned(), 125., true),
            Some(Cell::New) => ("From the query".to_owned(), 150., true),
            Some(Cell::Change) => (before, 80., true),
            Some(Cell::State) => ("State".to_owned(), 125., false),
            Some(Cell::Tick) | None => (String::new(), 40., false),
        };
        let built = Column::new(column.to_string(), name).width(width);
        if right { built.text_right() } else { built }
    }

    fn render_td(
        &mut self,
        place: usize,
        column: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let text = SharedString::from(self.text(place, column));
        let Some((index, _, line)) = self.line(place) else {
            return div();
        };
        match Cell::ALL.get(column) {
            // As high as a line of text, so that both are level.
            Some(Cell::Tick) => h_flex().h_5().when(line.new_figure().is_some(), |cell| {
                cell.child(
                    Checkbox::new(("review-tick", index))
                        .checked(line.ticked)
                        .accessibility_label("Fill this row")
                        .on_change(cx.listener(move |table, ticked: &bool, _, cx| {
                            table.delegate_mut().session.tick(index, *ticked);
                            cx.notify();
                        })),
                )
            }),
            Some(Cell::State) => h_flex().child(state_tag(line.state)),
            Some(Cell::Change) => plain(text).when(line.is_large_change(), |cell| {
                cell.text_color(cx.theme().warning)
            }),
            Some(Cell::Rule | Cell::Description) => {
                plain(text).text_color(cx.theme().muted_foreground)
            }
            _ => plain(text),
        }
    }

    fn cell_label(&self, place: usize, column: usize, _: &App) -> Option<SharedString> {
        Some(self.text(place, column).into())
    }

    fn cell_text(&self, place: usize, column: usize, _: &App) -> String {
        self.text(place, column)
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        h_flex()
            .id("review-empty")
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(if self.search.is_empty() {
                "No rows in this list"
            } else {
                "No row fits the search"
            })
    }
}

fn plain(text: SharedString) -> Div {
    div().w_full().truncate().child(text)
}
