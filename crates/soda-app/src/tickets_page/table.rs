//! The table of tickets.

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
use rust_decimal::Decimal;

use crate::{
    entries::EntryList,
    text,
    ticket_link::ticket_link,
    tickets::{Ticket, TicketList, TicketTab, step_text},
};

/// The columns with their widths.
const COLUMNS: [(&str, f32); 6] = [
    ("Ticket", 100.),
    ("Supplier", 150.),
    ("Summary", 260.),
    ("Status", 130.),
    ("Rows", 60.),
    ("To do", 190.),
];

struct Line {
    key: String,
    tab: TicketTab,
    texts: [SharedString; COLUMNS.len()],
}

/// The tickets and which of them are shown.
pub(super) struct Lines {
    pub(super) list: TicketList,
    all: Vec<Line>,
    shown: Vec<usize>,
    tab: TicketTab,
}

fn line(ticket: &Ticket<'_>) -> Line {
    let exported = ticket.exported;
    let own = |text: fn(&soda_core::ExportedTicket) -> &String| {
        exported.map_or_else(String::new, |ticket| text(ticket).clone())
    };
    let status = exported.map_or_else(|| "Not in the export".to_owned(), |own| own.status.clone());
    let rows = ticket.rows.len();
    let texts = [
        ticket.key.to_owned(),
        own(|ticket| &ticket.supplier),
        own(|ticket| &ticket.summary),
        status,
        if rows == 0 {
            String::new()
        } else {
            rows.to_string()
        },
        step_text(ticket.todo).to_owned(),
    ];
    Line {
        key: ticket.key.to_owned(),
        tab: TicketTab::of(ticket.todo),
        texts: texts.map(SharedString::from),
    }
}

impl Lines {
    pub(super) fn new(list: TicketList, entries: &EntryList) -> Self {
        let mut lines = Self {
            list,
            all: Vec::new(),
            shown: Vec::new(),
            tab: TicketTab::Enter,
        };
        lines.refresh(entries);
        lines
    }

    pub(super) fn refresh(&mut self, entries: &EntryList) {
        self.all = self.list.tickets(entries).iter().map(line).collect();
        let shown = self.all.iter().enumerate();
        let shown = shown.filter(|(_, line)| line.tab == self.tab);
        self.shown = shown.map(|(index, _)| index).collect();
    }

    pub(super) fn show(&mut self, tab: TicketTab, entries: &EntryList) {
        self.tab = tab;
        self.refresh(entries);
    }

    pub(super) fn tab(&self) -> TicketTab {
        self.tab
    }

    pub(super) fn count(&self, tab: TicketTab) -> usize {
        self.all.iter().filter(|line| line.tab == tab).count()
    }

    pub(super) fn len(&self) -> usize {
        self.shown.len()
    }

    fn line(&self, place: usize) -> Option<&Line> {
        self.all.get(*self.shown.get(place)?)
    }

    /// The ticket at `place`.
    pub(super) fn at(&self, place: usize) -> Option<&str> {
        self.line(place).map(|line| line.key.as_str())
    }

    /// Where a ticket stands.
    pub(super) fn place(&self, key: &str) -> Option<usize> {
        (0..self.len()).find(|place| self.at(*place) == Some(key))
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        self.line(place)
            .and_then(|line| line.texts.get(column).cloned())
            .unwrap_or_default()
    }
}

impl TableDelegate for Lines {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.len()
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
        if column == 0 {
            let link = ticket_link(("tickets-open", place), &text, self.list.links());
            return h_flex().child(link);
        }
        if column + 1 < COLUMNS.len() {
            return div().w_full().truncate().child(text);
        }
        let tag = match self.tab {
            TicketTab::Waiting | TicketTab::Done => Tag::secondary(),
            _ => Tag::warning(),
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
        let text = if !self.all.is_empty() {
            "No tickets here"
        } else if self.list.saved().export_file.is_none() {
            "Load the export of the ticket system first"
        } else {
            "Take over the tracking file, or add tickets by their numbers"
        };
        h_flex()
            .id("tickets-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(text)
    }
}

/// What the rows of a ticket are expected to bring.
pub(super) fn value(ticket: &Ticket<'_>) -> String {
    let sum: Decimal = ticket.rows.iter().map(|row| row.value).sum();
    text::amount(sum)
}
