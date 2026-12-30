//! The table of a contract's conditions.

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
use soda_core::{Aspect, ContractCondition, ContractRow, Matching};

use crate::{
    contracts::{ContractItem, ContractList, ContractTab},
    text,
};

/// The columns with their widths.
const COLUMNS: [(&str, f32); 4] = [
    ("Contract", 250.),
    ("Grants", 210.),
    ("Row in Excel", 270.),
    ("", 200.),
];

/// The items and which of them are shown.
pub(super) struct Items {
    pub(super) list: ContractList,
    tab: ContractTab,
    lines: Vec<(ContractItem, [SharedString; COLUMNS.len()])>,
}

impl Items {
    pub(super) fn new(list: ContractList) -> Self {
        let mut items = Self {
            list,
            tab: ContractTab::Open,
            lines: Vec::new(),
        };
        items.refresh();
        items
    }

    pub(super) fn tab(&self) -> ContractTab {
        self.tab
    }

    pub(super) fn set_tab(&mut self, tab: ContractTab) {
        self.tab = tab;
        self.refresh();
    }

    /// What stands at `place`.
    pub(super) fn at(&self, place: usize) -> Option<ContractItem> {
        self.lines.get(place).map(|(item, _)| *item)
    }

    /// Where something stands in the list shown.
    pub(super) fn place(&self, item: ContractItem) -> Option<usize> {
        self.lines.iter().position(|(own, _)| *own == item)
    }

    /// Looks again what belongs in the list.
    pub(super) fn refresh(&mut self) {
        let items = self.list.items(self.tab).into_iter();
        self.lines = items
            .filter_map(|item| Some((item, self.texts(item)?)))
            .collect();
    }

    fn texts(&self, item: ContractItem) -> Option<[SharedString; COLUMNS.len()]> {
        let texts = match item {
            ContractItem::Condition(index) => {
                let condition = self.list.condition(index)?;
                let rows = ContractList::rows_of(condition).into_iter();
                let rows: Vec<String> = rows
                    .filter_map(|row| Some(row_name(self.list.row(row)?)))
                    .collect();
                [
                    name(condition),
                    condition.term.offer.to_string(),
                    rows.join(", "),
                    state(condition),
                ]
            }
            ContractItem::Row(row) => {
                let row = self.list.row(row)?;
                let offer = row.offer.as_ref().map(ToString::to_string);
                [
                    "–".to_owned(),
                    offer.unwrap_or_default(),
                    row_name(row),
                    String::new(),
                ]
            }
            ContractItem::Text(index) => {
                let text = self.list.contract()?.to_read.get(index)?.clone();
                [text, String::new(), String::new(), String::new()]
            }
        };
        Some(texts.map(SharedString::from))
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        self.lines
            .get(place)
            .and_then(|(_, texts)| texts.get(column).cloned())
            .unwrap_or_default()
    }
}

/// A condition's name with its products or its invoice date.
pub(super) fn name(condition: &ContractCondition) -> String {
    let term = &condition.term;
    let due = term.once.as_ref().and_then(|own| own.due).map(text::day);
    match term.range.as_ref().or(due.as_ref()) {
        Some(more) => format!("{} · {more}", term.name),
        None => term.name.clone(),
    }
}

/// A row's number and description.
pub(super) fn row_name(row: &ContractRow) -> String {
    if row.id.is_empty() {
        row.description.clone()
    } else {
        format!("{} · {}", row.id, row.description)
    }
}

/// What a column of the comparison is called.
pub(super) fn aspect_name(aspect: Aspect) -> &'static str {
    match aspect {
        Aspect::Discount => "Discount",
        Aspect::Levels => "Levels",
        Aspect::Interpolation => "Interpolation",
        Aspect::Currency => "Currency",
        Aspect::Invoicing => "Invoicing",
        Aspect::Due => "Date",
        Aspect::Kind => "Kind",
        Aspect::Extension => "Validity",
        Aspect::Counts => "Agreement",
    }
}

/// What is to do about a condition, in a few words.
fn state(condition: &ContractCondition) -> String {
    let notes = [
        (condition.term.columns.unsure, "check columns"),
        (condition.term.limit.is_some(), "has a condition"),
    ];
    let notes = notes.into_iter().filter(|(is_shown, _)| *is_shown);
    let state = Some(row_state(condition)).filter(|state| !state.is_empty());
    let all: Vec<String> = state
        .into_iter()
        .chain(notes.map(|(_, note)| note.to_owned()))
        .collect();
    all.join(", ")
}

fn row_state(condition: &ContractCondition) -> String {
    let rows = match &condition.matching {
        Matching::Choose(rows) => return format!("{} possible", text::count(rows.len(), "row")),
        Matching::None => return "No row".to_owned(),
        Matching::Rows(rows) => rows,
    };
    let mut different: Vec<Aspect> = rows
        .iter()
        .flat_map(|row| &row.differences)
        .map(|found| found.aspect)
        .collect();
    different.sort_unstable();
    different.dedup();
    if !different.is_empty() {
        let names: Vec<&str> = different.into_iter().map(aspect_name).collect();
        return names.join(", ");
    }
    if rows.iter().any(|row| !row.unclear.is_empty()) {
        return "Not stated clearly".to_owned();
    }
    String::new()
}

impl TableDelegate for Items {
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
            .id("contracts-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child("Nothing in this list")
    }
}
