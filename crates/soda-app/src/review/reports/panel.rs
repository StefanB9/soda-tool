//! The panel for one entry: its figures, its VAT column and where its
//! supplier's reports belong.

use std::collections::BTreeSet;

use gpui_kit::{
    AppContext, Context, Div, ElementId, Entity, EventEmitter, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Window,
    component::{
        ActiveTheme, Selectable, Sizable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        searchable_list::SearchableListItem,
        select::{SearchableVec, Select, SelectEvent, SelectState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{Vat, VatKey};

use super::table::state_tag;
use crate::{
    reports::{Entry, EntryState, Item, ReportReview, groups},
    text,
};

/// What the user chose; reports are given by their position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    /// The supplier's number of a report.
    Supplier(usize, String),
    /// The rows' name for a product group.
    Row(usize, String, String),
    /// Whether a report's VAT rates count.
    RatesCount(usize, bool),
    /// The VAT column, or the rule's one again.
    Vat(VatKey, Option<Vat>),
    /// Everything about a report is right.
    Confirm(usize),
}

/// A value to choose, with its text.
#[derive(Debug, Clone)]
struct Choice {
    title: SharedString,
    value: String,
}

impl SearchableListItem for Choice {
    type Value = String;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &String {
        &self.value
    }
}

type ChoiceState = Entity<SelectState<SearchableVec<Choice>>>;

/// A report's part of the panel.
struct FileForm {
    index: usize,
    name: SharedString,
    supplier: ChoiceState,
    /// The product groups with their rows.
    groups: Vec<(SharedString, ChoiceState)>,
    /// Whether its VAT rates count; `None` if it has none.
    rates_count: Option<bool>,
    confirmed: bool,
}

/// The VAT columns to choose from.
struct VatForm {
    key: VatKey,
    columns: Vec<(SharedString, Vat)>,
    current: Option<Vat>,
    by_hand: bool,
}

/// The panel.
pub(super) struct Panel {
    entry: Option<Entry>,
    vat: Option<VatForm>,
    files: Vec<FileForm>,
    subscriptions: Vec<Subscription>,
}

impl EventEmitter<Change> for Panel {}

impl Panel {
    pub(super) fn new() -> Self {
        Self {
            entry: None,
            vat: None,
            files: Vec::new(),
            subscriptions: Vec::new(),
        }
    }

    /// Shows nothing.
    pub(super) fn clear(&mut self, cx: &mut Context<Self>) {
        *self = Self::new();
        cx.notify();
    }

    /// Shows an entry and its supplier's reports. If the entry is settled,
    /// the reports shown before stay.
    pub(super) fn show(
        &mut self,
        review: &ReportReview,
        item: Option<&Item>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.entry = item
            .and_then(|item| review.entries().iter().find(|entry| entry.item == *item))
            .cloned();
        self.vat = self
            .entry
            .as_ref()
            .and_then(|entry| vat_form(review, entry));
        let files: Vec<usize> = match &self.entry {
            Some(entry) => match (&entry.item, &entry.supplier_id) {
                (Item::File(file), _) => vec![*file],
                (_, Some(id)) => (0..review.files().len())
                    .filter(|&file| review.supplier(file) == Some(id))
                    .collect(),
                (_, None) => Vec::new(),
            },
            None => self.files.iter().map(|file| file.index).collect(),
        };
        self.subscriptions.clear();
        self.files = files
            .into_iter()
            .filter_map(|file| self.file_form(review, file, window, cx))
            .collect();
        cx.notify();
    }

    fn file_form(
        &mut self,
        review: &ReportReview,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<FileForm> {
        let file = review.files().get(index)?;
        let rows = &review.sheets().rows;
        let supplier = review.supplier(index);
        let suppliers: BTreeSet<(String, String)> = rows
            .iter()
            .map(|row| (row.supplier.clone(), row.key.supplier_id.clone()))
            .collect();
        let choices = suppliers
            .into_iter()
            .map(|(name, id)| Choice {
                title: name.into(),
                value: id,
            })
            .collect();
        let supplier_state = self.choice(choices, supplier, window, cx, move |id| {
            Change::Supplier(index, id)
        });
        let names: BTreeSet<&str> = rows
            .iter()
            .filter(|row| Some(row.key.supplier_id.as_str()) == supplier)
            .map(|row| row.name.as_str())
            .collect();
        let choices: Vec<Choice> = names
            .into_iter()
            .map(|name| Choice {
                title: if name.is_empty() {
                    "Row for the month or quarter".into()
                } else {
                    name.to_owned().into()
                },
                value: name.to_owned(),
            })
            .collect();
        let groups = groups(&file.report)
            .into_iter()
            .map(|group| {
                let chosen = review.row_name(index, group);
                let key = group.to_owned();
                let state = self.choice(choices.clone(), chosen, window, cx, move |name| {
                    Change::Row(index, key.clone(), name)
                });
                let title = if group.is_empty() {
                    "Everything".into()
                } else {
                    group.to_owned().into()
                };
                (title, state)
            })
            .collect();
        let has_rates = file
            .report
            .lines
            .iter()
            .any(|line| matches!(line.vat, soda_core::ReportedVat::Rate(_)));
        Some(FileForm {
            index,
            name: file.name.clone().into(),
            supplier: supplier_state,
            groups,
            rates_count: has_rates.then(|| review.rates_count(index)),
            confirmed: review.is_confirmed(index),
        })
    }

    /// A list to choose from that reports the choice as a change.
    fn choice(
        &mut self,
        choices: Vec<Choice>,
        chosen: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl Fn(String) -> Change + 'static,
    ) -> ChoiceState {
        let state = cx.new(|cx| {
            let mut state =
                SelectState::new(SearchableVec::new(choices), None, window, cx).searchable(true);
            if let Some(chosen) = chosen {
                state.set_selected_value(&chosen.to_owned(), window, cx);
            }
            state
        });
        self.subscriptions
            .push(cx.subscribe(&state, move |_, _, event, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    cx.emit(change(value.clone()));
                }
            }));
        state
    }

    fn vat_section(form: &VatForm, cx: &mut Context<Self>) -> Div {
        let buttons: Vec<_> = form
            .columns
            .iter()
            .enumerate()
            .map(|(index, (header, vat))| {
                let (key, vat) = (form.key.clone(), *vat);
                Button::new(("panel-vat", index))
                    .small()
                    .label(header.clone())
                    .selected(Some(vat) == form.current)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(Change::Vat(key.clone(), Some(vat)));
                    }))
            })
            .collect();
        let source = if form.by_hand {
            "Chosen by you, also for later quarters."
        } else {
            "Chosen by the rule: what the report says, or else the highest VAT with bookings."
        };
        let key = form.key.clone();
        section("VAT column", cx)
            .child(h_flex().flex_wrap().gap_2().children(buttons))
            .child(div().text_color(cx.theme().muted_foreground).child(source))
            .when(form.by_hand, |section| {
                section.child(
                    h_flex().child(
                        Button::new("panel-vat-rule")
                            .small()
                            .label("Use the rule again")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(Change::Vat(key.clone(), None));
                            })),
                    ),
                )
            })
    }

    fn file_section(form: &FileForm, cx: &mut Context<Self>) -> Div {
        let index = form.index;
        let muted = cx.theme().muted_foreground;
        let field = |id: ElementId, label: SharedString, state: &ChoiceState| {
            v_flex()
                .gap_1()
                .child(div().text_color(muted).child(label.clone()))
                .child(
                    Select::new(state)
                        .id(id)
                        .placeholder("Choose")
                        .search_placeholder("Search")
                        .accessibility_label(label),
                )
        };
        let groups: Vec<_> = form
            .groups
            .iter()
            .enumerate()
            .map(|(group, (title, state))| {
                let id = format!("panel-group-{index}-{group}");
                field(SharedString::from(id).into(), title.clone(), state)
            })
            .collect();
        v_flex()
            .gap_3()
            .child(div().truncate().child(form.name.clone()))
            .child(field(
                ("panel-supplier", index).into(),
                "Supplier".into(),
                &form.supplier,
            ))
            .children(groups)
            .when_some(form.rates_count, |section, count| {
                section.child(
                    Checkbox::new(("panel-rates", index))
                        .label("The report's VAT rates count")
                        .checked(count)
                        .on_change(cx.listener(move |_, count: &bool, _, cx| {
                            cx.emit(Change::RatesCount(index, *count));
                        })),
                )
            })
            .when(!form.confirmed, |section| {
                section.child(
                    h_flex().child(
                        Button::new(("panel-confirm", index))
                            .primary()
                            .label("Confirm")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(Change::Confirm(index));
                            })),
                    ),
                )
            })
    }
}

/// The columns of the entry's country, if it has a VAT column.
fn vat_form(review: &ReportReview, entry: &Entry) -> Option<VatForm> {
    let (key, current) = match &entry.item {
        Item::Cell(cell) => (&cell.key, Some(cell.vat)),
        Item::Open(soda_core::Open::Vat(key)) => (key, None),
        _ => return None,
    };
    let columns: Vec<_> = review
        .sheets()
        .columns
        .iter()
        .filter(|column| {
            column.quarter == review.quarter().number() && column.country == key.country
        })
        .map(|column| (text::vat_header(&column.header).into(), column.vat))
        .collect();
    Some(VatForm {
        key: key.clone(),
        columns,
        current,
        by_hand: review.choices().vats.contains_key(key),
    })
}

/// What the user should know about an entry.
fn hint(entry: &Entry) -> Option<&'static str> {
    Some(match (entry.state, &entry.item) {
        (EntryState::NoSupplier, _) => {
            "Nothing in the workbook fits this report. Choose its supplier below."
        }
        (EntryState::Unconfirmed, _) => {
            "The rows below are suggestions from the figures already in the workbook. Check them \
             and confirm; the app remembers them for the next quarter."
        }
        (EntryState::Open, Item::Open(soda_core::Open::Months(..))) => {
            "The figures may be incomplete, so nothing is ticked."
        }
        (EntryState::Open, _) => "The supplier is not filled until this is settled.",
        (EntryState::Waiting, _) => {
            "It can be filled once the open points of the supplier are settled."
        }
        (EntryState::Elsewhere, _) => {
            "Another VAT column of this country already has a figure. Tick this cell only if both \
             are right; otherwise the purchases count twice."
        }
        (EntryState::Protected, _) => {
            "The cell has a formula or a text that the app doesn't replace."
        }
        (EntryState::Unexplained, _) => {
            "The workbook has a figure here, but the report has none. The app doesn't change it."
        }
        (EntryState::Differs, _) => "Your figure stays unless you tick the cell.",
        (EntryState::Ready | EntryState::Same, _) => return None,
    })
}

/// A titled part of the panel.
fn section(title: &'static str, cx: &Context<Panel>) -> Div {
    v_flex()
        .gap_2()
        .child(div().text_color(cx.theme().muted_foreground).child(title))
}

/// The figures of the entry's cell.
fn figures(entry: &Entry) -> Vec<(&'static str, String)> {
    match &entry.item {
        Item::Cell(cell) => vec![
            ("Quarter before", text::amount_or_dash(cell.previous)),
            (
                "In the workbook",
                text::amount_or_dash(cell.current.amount()),
            ),
            ("From the report", text::amount(cell.amount)),
        ],
        Item::Unexplained(.., amount) => {
            vec![("In the workbook", text::amount_or_dash(*amount))]
        }
        Item::File(_) | Item::Open(_) => Vec::new(),
    }
}

fn entry_section(entry: &Entry, cx: &Context<Panel>) -> Div {
    let place = match &entry.item {
        Item::Cell(cell) => format!("Row {} · {} · {}", cell.row, entry.country, entry.vat),
        Item::Unexplained(row, ..) => format!("Row {row} · {} · {}", entry.country, entry.vat),
        Item::File(_) | Item::Open(_) => String::new(),
    };
    v_flex()
        .gap_3()
        .child(
            h_flex()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_lg()
                        .child(entry.supplier.clone()),
                )
                .child(state_tag(entry.state)),
        )
        .child(
            v_flex()
                .child(entry.description.clone())
                .when(!place.is_empty(), |lines| {
                    lines.child(div().text_color(cx.theme().muted_foreground).child(place))
                }),
        )
        .children(hint(entry).map(|hint| div().child(hint)))
        .children(figures(entry).into_iter().map(|(label, amount)| {
            h_flex()
                .justify_between()
                .child(div().text_color(cx.theme().muted_foreground).child(label))
                .child(amount)
        }))
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = v_flex().size_full().p_4().gap_5();
        if self.entry.is_none() && self.files.is_empty() {
            return panel.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child("Click a line to see its figures and where the report belongs."),
            );
        }
        let vat = self.vat.as_ref().map(|form| Self::vat_section(form, cx));
        let files: Vec<_> = self
            .files
            .iter()
            .map(|form| Self::file_section(form, cx))
            .collect();
        panel
            .children(self.entry.as_ref().map(|entry| entry_section(entry, cx)))
            .children(vat)
            .child(section("Report", cx).gap_5().children(files))
    }
}
