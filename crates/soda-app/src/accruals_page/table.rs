//! The table of a closing's lines.

use gpui_kit::{
    App, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, h_flex,
        table::{Column, TableDelegate, TableState},
    },
    div,
};
use soda_core::{ClosingLine, Counts};

use crate::{
    accruals::{AccrualList, AccrualTab, LateLine},
    outputs::words,
    text,
};

/// A column: its name, its width and whether it holds amounts.
type Head = (&'static str, f32, bool);

const SUMMARY: [Head; 7] = [
    ("Company", 100., false),
    ("Type", 160., false),
    ("Supplier", 280., false),
    ("To be invoiced IFRS €", 185., true),
    ("To be invoiced HGB €", 185., true),
    ("Accrual IFRS €", 160., true),
    ("Accrual HGB €", 160., true),
];
const LINES: [Head; 8] = [
    ("Condition", 95., false),
    ("Supplier", 170., false),
    ("IFRS €", 125., true),
    ("HGB €", 125., true),
    ("To be invoiced €", 140., true),
    ("Counts for", 110., false),
    ("Type", 120., false),
    ("Description", 300., false),
];
const CHANGES: [Head; 7] = [
    ("Supplier", 200., false),
    ("Line", 230., false),
    ("IFRS before", 130., true),
    ("IFRS now", 130., true),
    ("Difference", 130., true),
    ("HGB before", 130., true),
    ("HGB now", 130., true),
];

const MISSING: [Head; 5] = [
    ("Supplier", 240., false),
    ("Missing since", 120., false),
    ("Conditions", 100., true),
    ("Depends on it €", 150., true),
    ("Now", 170., false),
];

const LATER: [Head; 8] = [
    ("Condition", 95., false),
    ("Supplier", 240., false),
    ("Quarter", 90., false),
    ("Posted on", 110., false),
    ("What", 120., false),
    ("Amount", 130., true),
    ("Currency", 85., false),
    ("€", 130., true),
];

/// The closing and which of its lines are shown.
pub(super) struct Rows {
    pub(super) list: AccrualList,
    tab: AccrualTab,
    search: String,
    /// Positions in the closing, if they have one, and the columns' texts.
    lines: Vec<(Option<usize>, Vec<SharedString>)>,
}

/// Where a line counts, in words.
pub(super) fn counts(counts: Counts) -> &'static str {
    match (counts.ifrs, counts.hgb) {
        (true, true) => "IFRS, HGB",
        (true, false) => "IFRS",
        (false, true) => "HGB",
        (false, false) => "–",
    }
}

fn texts<const N: usize>(texts: [String; N]) -> Vec<SharedString> {
    texts.into_iter().map(SharedString::from).collect()
}

fn line_texts(line: &ClosingLine) -> Vec<SharedString> {
    let open = line.open();
    texts([
        line.condition.clone(),
        line.supplier.clone(),
        text::amount_or_dash(open.ifrs),
        text::amount_or_dash(open.hgb),
        text::amount(line.parts().to_invoice.ifrs),
        counts(line.counts).to_owned(),
        line.kind.map_or("Not known", words::kind).to_owned(),
        line.description.clone(),
    ])
}

fn late_texts(line: &LateLine) -> Vec<SharedString> {
    let posting = &line.posting;
    let what = if line.is_correction {
        "Correction"
    } else {
        "First invoice"
    };
    texts([
        posting.condition.clone(),
        line.supplier.clone(),
        text::quarter(posting.quarter),
        text::day(posting.day),
        what.to_owned(),
        text::amount(posting.amount),
        posting.currency.clone(),
        text::amount(posting.euros),
    ])
}

impl Rows {
    pub(super) fn new(list: AccrualList) -> Self {
        let mut rows = Self {
            list,
            tab: AccrualTab::Summary,
            search: String::new(),
            lines: Vec::new(),
        };
        rows.refresh();
        rows
    }

    pub(super) fn tab(&self) -> AccrualTab {
        self.tab
    }

    pub(super) fn set_tab(&mut self, tab: AccrualTab) {
        self.tab = tab;
        self.refresh();
    }

    pub(super) fn set_search(&mut self, search: String) {
        self.search = search;
        self.refresh();
    }

    /// The position of the line shown at `place`.
    pub(super) fn at(&self, place: usize) -> Option<usize> {
        self.lines.get(place)?.0
    }

    /// Looks again what belongs in the list.
    pub(super) fn refresh(&mut self) {
        let search = self.search.as_str();
        self.lines = match self.tab {
            AccrualTab::Summary => self
                .list
                .summary(search)
                .into_iter()
                .map(|line| {
                    let texts = texts([
                        line.company,
                        words::kind(line.kind).to_owned(),
                        line.supplier,
                        text::amount(line.parts.to_invoice.ifrs),
                        text::amount(line.parts.to_invoice.hgb),
                        text::amount(line.parts.accrual.ifrs),
                        text::amount(line.parts.accrual.hgb),
                    ]);
                    (None, texts)
                })
                .collect(),
            AccrualTab::Changes => self
                .list
                .changes(search)
                .into_iter()
                .map(|change| {
                    let texts = texts([
                        change.supplier.clone(),
                        line_name(&change.key).to_owned(),
                        text::amount(change.before.ifrs),
                        text::amount(change.after.ifrs),
                        text::amount(change.after.ifrs - change.before.ifrs),
                        text::amount(change.before.hgb),
                        text::amount(change.after.hgb),
                    ]);
                    (None, texts)
                })
                .collect(),
            AccrualTab::Missing => self
                .list
                .missing(search)
                .into_iter()
                .map(|(index, one)| {
                    let now = if one.estimated {
                        "Estimated"
                    } else {
                        "No purchases"
                    };
                    let texts = texts([
                        one.supplier.clone(),
                        text::quarter(one.since),
                        one.conditions.to_string(),
                        text::amount(one.amount),
                        now.to_owned(),
                    ]);
                    (Some(index), texts)
                })
                .collect(),
            AccrualTab::Later => self
                .list
                .later(search)
                .into_iter()
                .map(|line| (None, late_texts(line)))
                .collect(),
            tab => self
                .list
                .shown(tab, search)
                .into_iter()
                .filter_map(|index| Some((Some(index), line_texts(self.list.line(index)?))))
                .collect(),
        };
    }

    fn head(&self) -> &'static [Head] {
        match self.tab {
            AccrualTab::Summary => &SUMMARY,
            AccrualTab::Changes => &CHANGES,
            AccrualTab::Missing => &MISSING,
            AccrualTab::Later => &LATER,
            _ => &LINES,
        }
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        let texts = self.lines.get(place);
        texts
            .and_then(|(_, texts)| texts.get(column).cloned())
            .unwrap_or_default()
    }
}

/// A line's key as the user knows it.
fn line_name(key: &str) -> &str {
    match key.split_once('|') {
        Some(("draft", id)) => id,
        Some(("estimate", _)) => "Estimate",
        Some(("adjustment", _)) => "Adjustment",
        _ => key,
    }
}

impl TableDelegate for Rows {
    fn columns_count(&self, _: &App) -> usize {
        self.head().len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.lines.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let (name, width, amount) = self.head().get(column).copied().unwrap_or_default();
        let built = Column::new(column.to_string(), name).width(width);
        if amount { built.text_right() } else { built }
    }

    fn render_td(
        &mut self,
        place: usize,
        column: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div().w_full().truncate().child(self.text(place, column))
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
            .id("accruals-empty")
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
