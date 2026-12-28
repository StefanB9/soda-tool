//! The table of reports or suppliers.

use gpui_kit::{
    App, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, h_flex,
        table::{Column, TableDelegate, TableState},
        tag::Tag,
    },
    div,
};
use soda_core::{ReportPeriod, Rhythm};

use crate::{
    reporting::{ReportLine, ReportTab, ReportingList, Sender, period_text},
    text,
};

/// The columns of the reports with their widths.
const REPORTS: [(&str, f32); 5] = [
    ("Supplier", 230.),
    ("Period", 110.),
    ("Rows entered", 120.),
    ("Since", 120.),
    ("Note", 260.),
];
/// The columns of the suppliers.
const SENDERS: [(&str, f32); 5] = [
    ("Supplier", 230.),
    ("Reports", 150.),
    ("Conditions", 110.),
    ("Rows", 90.),
    ("", 90.),
];

/// A line of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReportItem {
    /// A supplier's report for a period.
    Report(String, ReportPeriod),
    /// A supplier.
    Sender(String),
}

struct Line {
    item: ReportItem,
    tab: ReportTab,
    texts: [SharedString; REPORTS.len()],
    needs_user: bool,
}

/// How often a supplier reports, in a word.
pub(super) fn rhythm_text(rhythm: Option<Rhythm>) -> &'static str {
    match rhythm {
        Some(Rhythm::Monthly) => "Monthly",
        Some(Rhythm::Quarterly) => "Quarterly",
        Some(Rhythm::Yearly) => "Yearly",
        None => "Not at all",
    }
}

fn report_line(line: &ReportLine<'_>) -> Line {
    let since = line
        .status
        .day(line.step)
        .map_or_else(String::new, text::day);
    let texts = [
        line.supplier.to_owned(),
        period_text(line.period),
        line.rows(),
        since,
        line.status.note.clone(),
    ];
    Line {
        item: ReportItem::Report(line.supplier.to_owned(), line.period),
        tab: line.tab,
        texts: texts.map(SharedString::from),
        needs_user: false,
    }
}

fn sender_line(sender: &Sender<'_>) -> Line {
    let count = |count: Option<usize>| count.unwrap_or_default().to_string();
    let texts = [
        sender.name.to_owned(),
        if sender.is_new {
            ""
        } else {
            rhythm_text(sender.rhythm)
        }
        .to_owned(),
        count(sender.own.map(|own| own.conditions)),
        count(sender.own.map(|own| own.rows.len())),
        if sender.is_new { "New" } else { "" }.to_owned(),
    ];
    Line {
        item: ReportItem::Sender(sender.name.to_owned()),
        tab: ReportTab::Senders,
        texts: texts.map(SharedString::from),
        needs_user: sender.is_new,
    }
}

/// The reports and which of them are shown.
pub(super) struct Lines {
    pub(super) list: ReportingList,
    all: Vec<Line>,
    shown: Vec<usize>,
    tab: ReportTab,
}

impl Lines {
    /// Starts with the suppliers while one of them is new.
    pub(super) fn new(list: ReportingList) -> Self {
        let tab = if list.undecided().is_empty() {
            ReportTab::Missing
        } else {
            ReportTab::Senders
        };
        let mut lines = Self {
            list,
            all: Vec::new(),
            shown: Vec::new(),
            tab,
        };
        lines.refresh();
        lines
    }

    pub(super) fn refresh(&mut self) {
        let reports = self.list.lines();
        let reports = reports.iter().map(report_line);
        let senders = self.list.senders();
        self.all = reports.chain(senders.iter().map(sender_line)).collect();
        let shown = self.all.iter().enumerate();
        let shown = shown.filter(|(_, line)| line.tab == self.tab);
        self.shown = shown.map(|(index, _)| index).collect();
    }

    pub(super) fn show(&mut self, tab: ReportTab) {
        self.tab = tab;
        self.refresh();
    }

    pub(super) fn tab(&self) -> ReportTab {
        self.tab
    }

    pub(super) fn count(&self, tab: ReportTab) -> usize {
        self.all.iter().filter(|line| line.tab == tab).count()
    }

    pub(super) fn len(&self) -> usize {
        self.shown.len()
    }

    fn line(&self, place: usize) -> Option<&Line> {
        self.all.get(*self.shown.get(place)?)
    }

    /// What stands at `place`.
    pub(super) fn at(&self, place: usize) -> Option<&ReportItem> {
        self.line(place).map(|line| &line.item)
    }

    /// Where something stands.
    pub(super) fn place(&self, item: &ReportItem) -> Option<usize> {
        (0..self.len()).find(|place| self.at(*place) == Some(item))
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        self.line(place)
            .and_then(|line| line.texts.get(column).cloned())
            .unwrap_or_default()
    }
}

impl TableDelegate for Lines {
    fn columns_count(&self, _: &App) -> usize {
        REPORTS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let columns = if self.tab == ReportTab::Senders {
            SENDERS
        } else {
            REPORTS
        };
        let (name, width) = columns.get(column).copied().unwrap_or_default();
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
        let is_tag =
            column + 1 == REPORTS.len() && self.line(place).is_some_and(|line| line.needs_user);
        if is_tag {
            h_flex().child(Tag::warning().outline().child(text))
        } else {
            div().w_full().truncate().child(text)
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
        let has_reports = self.all.iter().any(|line| line.tab != ReportTab::Senders);
        h_flex()
            .id("reporting-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(if has_reports {
                "No reports here"
            } else {
                "Say under \"Suppliers\" who sends reports"
            })
    }
}
