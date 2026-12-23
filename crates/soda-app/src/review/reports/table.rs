//! The table of the report page.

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

use crate::{
    reports::{Entry, EntryState, Item, ReportReview},
    session::{Tab, is_large},
    text,
};

/// The columns, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    Tick,
    Supplier,
    Description,
    Country,
    Vat,
    Current,
    New,
    Change,
    State,
}

impl Cell {
    const ALL: [Self; 9] = [
        Self::Tick,
        Self::Supplier,
        Self::Description,
        Self::Country,
        Self::Vat,
        Self::Current,
        Self::New,
        Self::Change,
        Self::State,
    ];
}

/// The review and which of its entries are shown.
pub(super) struct Entries {
    pub(super) review: ReportReview,
    tab: Tab,
    search: String,
    /// Positions of the entries shown.
    shown: Vec<usize>,
}

impl Entries {
    pub(super) fn new(review: ReportReview) -> Self {
        let mut entries = Self {
            review,
            tab: Tab::ToDo,
            search: String::new(),
            shown: Vec::new(),
        };
        entries.refresh();
        entries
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

    /// The position of the entry shown at `place`.
    pub(super) fn at(&self, place: usize) -> Option<usize> {
        self.shown.get(place).copied()
    }

    /// Looks again which entries belong in the list.
    pub(super) fn refresh(&mut self) {
        self.shown = self.review.shown(self.tab, &self.search);
    }

    fn entry(&self, place: usize) -> Option<(usize, &Entry)> {
        let index = self.at(place)?;
        Some((index, self.review.entries().get(index)?))
    }

    fn text(&self, place: usize, column: usize) -> String {
        let (Some((_, entry)), Some(cell)) = (self.entry(place), Cell::ALL.get(column)) else {
            return String::new();
        };
        match (cell, &entry.item) {
            (Cell::Supplier, _) => entry.supplier.clone(),
            (Cell::Description, _) => entry.description.clone(),
            (Cell::Country, _) => entry.country.to_owned(),
            (Cell::Vat, _) => entry.vat.clone(),
            (Cell::Current, Item::Cell(planned)) => text::amount_or_dash(planned.current.amount()),
            (Cell::Current, Item::Unexplained(.., amount)) => text::amount_or_dash(*amount),
            (Cell::New, Item::Cell(planned)) => text::amount(planned.amount),
            (Cell::New, Item::Unexplained(..)) => text::amount_or_dash(None),
            (Cell::Change, Item::Cell(_)) => {
                entry.change.map_or_else(|| "–".to_owned(), text::percent)
            }
            (Cell::Tick | Cell::Current | Cell::New | Cell::Change, _) => String::new(),
            (Cell::State, _) => state_text(entry.state).to_owned(),
        }
    }
}

/// A state in a word or two.
pub(super) fn state_text(state: EntryState) -> &'static str {
    match state {
        EntryState::NoSupplier => "No supplier",
        EntryState::Unconfirmed => "Confirm",
        EntryState::Open => "Missing",
        EntryState::Waiting => "Waiting",
        EntryState::Ready => "Ready",
        EntryState::Differs => "Differs",
        EntryState::Same => "Same",
        EntryState::Elsewhere => "Other column",
        EntryState::Protected => "By hand",
        EntryState::Unexplained => "Not in report",
    }
}

/// A coloured label for a state.
pub(super) fn state_tag(state: EntryState) -> Tag {
    let tag = match state {
        EntryState::NoSupplier
        | EntryState::Open
        | EntryState::Elsewhere
        | EntryState::Protected
        | EntryState::Unexplained => Tag::warning(),
        EntryState::Unconfirmed | EntryState::Differs => Tag::info(),
        EntryState::Ready | EntryState::Same => Tag::success(),
        EntryState::Waiting => Tag::secondary(),
    };
    tag.outline().child(state_text(state))
}

impl TableDelegate for Entries {
    fn columns_count(&self, _: &App) -> usize {
        Cell::ALL.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.shown.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let before = match self.review.quarter().number() {
            1 => "Change".to_owned(),
            number => format!("vs. Q{}", number - 1),
        };
        let (name, width, right) = match Cell::ALL.get(column) {
            Some(Cell::Supplier) => ("Supplier".to_owned(), 150., false),
            Some(Cell::Description) => ("Row".to_owned(), 240., false),
            Some(Cell::Country) => ("Country".to_owned(), 75., false),
            Some(Cell::Vat) => ("VAT column".to_owned(), 95., false),
            Some(Cell::Current) => ("In the workbook".to_owned(), 125., true),
            Some(Cell::New) => ("From the report".to_owned(), 125., true),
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
        let Some((index, entry)) = self.entry(place) else {
            return div();
        };
        match Cell::ALL.get(column) {
            // As high as a line of text, so that both are level.
            Some(Cell::Tick) => h_flex().h_5().when(entry.fillable, |cell| {
                cell.child(
                    Checkbox::new(("reports-tick", index))
                        .checked(entry.ticked)
                        .accessibility_label("Fill this cell")
                        .on_change(cx.listener(move |table, ticked: &bool, _, cx| {
                            table.delegate_mut().review.tick(index, *ticked);
                            cx.notify();
                        })),
                )
            }),
            Some(Cell::State) => h_flex().child(state_tag(entry.state)),
            Some(Cell::Change) => plain(text).when(is_large(entry.change), |cell| {
                cell.text_color(cx.theme().warning)
            }),
            Some(Cell::Description) => plain(text).text_color(cx.theme().muted_foreground),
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
            .id("reports-empty")
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(if self.search.is_empty() {
                "Nothing in this list"
            } else {
                "Nothing fits the search"
            })
    }
}

fn plain(text: SharedString) -> Div {
    div().w_full().truncate().child(text)
}
