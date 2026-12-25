//! Reasons for changed amounts, and the list of corrections.

use gpui_kit::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::Input,
        table::{Column, DataTable, TableDelegate, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{Progress, Quarter};

use super::OutputsPage;
use crate::{
    outputs::{
        OutputList,
        corrections::{Billed, CorrectionLine, Reason},
    },
    text,
};

/// The columns with their widths; the fifth to seventh are amounts.
const COLUMNS: [(&str, f32); 10] = [
    ("Quarter", 75.),
    ("Condition", 95.),
    ("Supplier", 150.),
    ("Currency", 75.),
    ("Invoiced", 115.),
    ("Corrected", 115.),
    ("Difference", 115.),
    ("Reason", 290.),
    ("Noted", 100.),
    ("Billed", 260.),
];

/// The corrections shown.
#[derive(Default)]
pub(super) struct Corrections {
    /// `None` for all quarters.
    quarter: Option<Quarter>,
    lines: Vec<[SharedString; COLUMNS.len()]>,
}

impl Corrections {
    /// Looks again which corrections belong in the list.
    fn refresh(&mut self, list: &OutputList, search: &str) {
        let lines = list.corrections(self.quarter, search);
        // The newest quarter is the most interesting one.
        self.lines = lines.iter().rev().map(texts).collect();
    }

    fn text(&self, place: usize, column: usize) -> SharedString {
        let texts = self.lines.get(place);
        texts
            .and_then(|texts| texts.get(column).cloned())
            .unwrap_or_default()
    }
}

fn texts(line: &CorrectionLine<'_>) -> [SharedString; COLUMNS.len()] {
    let one = line.correction;
    let billed = match line.billed {
        Billed::In(name) => name.to_owned(),
        Billed::NotUsed(name) => format!("Not used: {name}"),
        Billed::ByAccounting => "To be cancelled by accounting".to_owned(),
    };
    [
        text::quarter(one.quarter),
        one.condition.clone(),
        one.supplier.clone(),
        one.currency.clone(),
        text::amount(one.before),
        text::amount(one.after),
        text::amount(one.after - one.before),
        one.reason.clone(),
        text::day(one.day),
        billed,
    ]
    .map(SharedString::from)
}

impl TableDelegate for Corrections {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.lines.len()
    }

    fn column(&self, column: usize, _: &App) -> Column {
        let (name, width) = COLUMNS.get(column).copied().unwrap_or_default();
        let built = Column::new(column.to_string(), name).width(width);
        if matches!(column, 4..=6) {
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
            .id("corrections-empty")
            .test_support()
            .size_full()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child("No corrections")
    }
}

impl OutputsPage {
    /// Shows the corrections again after they, the files or the search
    /// changed.
    pub(super) fn refresh_corrections(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value();
        let amounts = self.table.clone();
        self.corrections.update(cx, |table, cx| {
            let list = &amounts.read(cx).delegate().list;
            // The list and the table are two entities.
            table.delegate_mut().refresh(list, &search);
            table.refresh(cx);
        });
    }

    /// Remembers why amounts changed and ticks those that can be billed.
    fn correct(&mut self, indexes: &[usize], cx: &mut Context<Self>) {
        let reason = self.reason.read(cx).value();
        let list = self.list(cx);
        let noted: Vec<_> = indexes
            .iter()
            .filter_map(|&index| list.correction(index, &reason, self.today.day))
            .collect();
        let saved = self.store.borrow_mut().note_corrections(&noted);
        let corrections = saved.and_then(|()| self.store.borrow().corrections());
        match corrections {
            Ok(corrections) => {
                self.message = None;
                self.table.update(cx, |table, cx| {
                    let list = &mut table.delegate_mut().list;
                    list.set_corrections(corrections);
                    for &index in indexes {
                        list.tick(index, true);
                    }
                    cx.notify();
                });
                self.refresh_corrections(cx);
                cx.notify();
            }
            Err(error) => self.fail(&error, cx),
        }
    }

    /// Where the user says why the selected amount changed.
    pub(super) fn reason_section(&self, index: usize, cx: &Context<Self>) -> Div {
        let list = self.list(cx);
        let theme = cx.theme();
        let (color, note) = match list.reason(index) {
            Reason::Missing => (
                theme.muted_foreground,
                "It was invoiced differently before. Say why to be able to bill it again.",
            ),
            Reason::Before(_) => (
                theme.warning,
                "This reason was given before the amount or its file changed. Save it again or \
                 change it.",
            ),
            Reason::Given(_) => (theme.success, "The reason is saved."),
        };
        let open = list
            .line(index)
            .is_some_and(|(item, _)| matches!(item.state, Progress::Open(_)));
        let quarters = list.changed_quarters(index);
        let several = quarters.len() > 1;
        let empty = self.reason.read(cx).value().trim().is_empty();
        v_flex()
            .gap_2()
            .child(div().text_color(color).child(note))
            .child(
                div()
                    .id("outputs-reason")
                    .test_support()
                    .child(Input::new(&self.reason)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("outputs-correct")
                            .primary()
                            .label(if open {
                                "Save reason and tick"
                            } else {
                                "Save reason"
                            })
                            .disabled(empty)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.correct(&[index], cx);
                            })),
                    )
                    .when(several, |row| {
                        row.child(
                            Button::new("outputs-correct-all")
                                .label(format!("Use for all {} quarters", quarters.len()))
                                .disabled(empty)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.correct(&quarters, cx);
                                })),
                        )
                    }),
            )
    }

    pub(super) fn corrections_view(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.corrections.read(cx).delegate().quarter;
        let quarters = self.list(cx).corrected_quarters();
        let choices: Vec<_> = std::iter::once(None)
            .chain(quarters.into_iter().map(Some))
            .enumerate()
            .map(|(index, quarter)| {
                Button::new(("corrections-quarter", index))
                    .small()
                    .label(quarter.map_or_else(|| "All".to_owned(), text::quarter))
                    .selected(quarter == shown)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.corrections
                            .update(cx, |table, _| table.delegate_mut().quarter = quarter);
                        this.refresh_corrections(cx);
                        cx.notify();
                    }))
            })
            .collect();
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(h_flex().gap_1().children(choices))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(DataTable::new(&self.corrections).accessibility_label("Corrections")),
            )
    }
}
