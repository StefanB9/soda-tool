//! The check page: what is wrong with a workbook copy.

mod changes;
mod conditions;
mod sources;
mod table;

use std::{collections::BTreeSet, mem, path::PathBuf};

use anyhow::Result;
use gpui_kit::{
    AppContext, Context, Div, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Selectable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex,
        input::{InputEvent, InputState},
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use soda_core::{Check, Finding, Place, Snapshot};
use soda_store::CheckedCopy;
use tracing::error;

pub(crate) use self::sources::Rechecked;
use self::{changes::ChangesView, table::Findings};
use crate::{
    app::{SharedStore, Today},
    changes::Changes,
    files::{self, Checked},
    findings::{FindingList, FindingTab, words::words},
    panel::{beside, decision},
    review::Closed,
    sources::SourceLine,
    text,
};

/// The most places listed; more help nobody.
const MOST_PLACES: usize = 200;

/// The page.
pub(crate) struct CheckPage {
    path: PathBuf,
    store: SharedStore,
    today: Today,
    /// Holds the findings as its data source.
    table: Entity<TableState<Findings>>,
    /// Why the user accepts the selected finding.
    reason: Entity<InputState>,
    /// The ticked conditions of the selected finding.
    ticked: BTreeSet<String>,
    changes: Entity<ChangesView>,
    /// True if the changes are shown instead of the findings.
    shows_changes: bool,
    selected: Option<usize>,
    error: Option<SharedString>,
    /// How the comparison with the source files went.
    sources: Vec<SourceLine>,
    /// True while the workbook is checked again.
    checking: bool,
    /// True if the discounts of this copy are the first that were seen.
    first_discounts: bool,
    rechecked: Option<Checked>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<Closed> for CheckPage {}

impl CheckPage {
    /// The findings of a workbook.
    pub(crate) fn new(
        mut checked: Checked,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (accepted, mut error) = match store.borrow().accepted() {
            Ok(accepted) => (accepted, None),
            Err(error) => (Vec::new(), Some(format!("{error:#}").into())),
        };
        let first_discounts =
            compare_discounts(store, &mut checked.check).unwrap_or_else(|problem| {
                error!(
                    error = format!("{problem:#}"),
                    "cannot compare the discounts"
                );
                error = Some(format!("{problem:#}").into());
                false
            });
        let snapshot = mem::take(&mut checked.check.snapshot);
        let name = files::file_name(&checked.path);
        let changes = match remember(store, &name, today, &snapshot) {
            Ok((own, copies)) => Changes::new(snapshot, copies, Some(own)),
            Err(problem) => {
                error!(error = format!("{problem:#}"), "cannot remember the copy");
                error = Some(format!("{problem:#}").into());
                Changes::new(snapshot, Vec::new(), None)
            }
        };
        let changes = cx.new(|cx| ChangesView::new(changes, store, window, cx));
        let list = FindingList::new(checked.check, today.quarter, accepted);
        let table = cx.new(|cx| {
            TableState::new(Findings::new(list), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let reason = cx.new(|cx| InputState::new(window, cx).placeholder("Why is this fine?"));
        let subscriptions = [
            cx.subscribe_in(&table, window, |this, table, event, window, cx| {
                if let TableEvent::SelectRow(place) = event
                    && let Some(index) = table.read(cx).delegate().at(*place)
                {
                    this.select(index, window, cx);
                }
            }),
            // The button depends on the text.
            cx.subscribe(&reason, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            // The tab shows their number.
            cx.observe(&changes, |_, _, cx| cx.notify()),
        ];
        Self {
            path: checked.path,
            store: store.clone(),
            today,
            table,
            reason,
            ticked: BTreeSet::new(),
            changes,
            shows_changes: false,
            selected: None,
            error,
            sources: checked.sources,
            checking: false,
            first_discounts,
            rechecked: None,
            _subscriptions: subscriptions,
        }
    }

    /// Shows a finding, with the reason it was accepted for before.
    pub(crate) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(index);
        let list = &self.table.read(cx).delegate().list;
        let finding = list.get(index);
        if finding.is_some_and(Finding::is_by_condition) {
            self.tick_first(index, window, cx);
        } else {
            let old = finding.and_then(|finding| list.standing(finding).accepted());
            let reason = old.map_or_else(String::new, |old| old.reason.clone());
            self.set_reason(&reason, window, cx);
        }
        cx.notify();
    }

    /// Shows a list of findings.
    pub(crate) fn show_tab(&mut self, tab: FindingTab, cx: &mut Context<Self>) {
        self.selected = None;
        self.shows_changes = false;
        self.table.update(cx, |table, cx| {
            table.delegate_mut().set_tab(tab);
            table.clear_selection(cx);
            table.refresh(cx);
        });
        cx.notify();
    }

    fn accept(&mut self, index: usize, cx: &mut Context<Self>) {
        let reason = self.reason.read(cx).value();
        let list = &self.table.read(cx).delegate().list;
        let Some(accepted) = list.acceptance(index, &reason, self.today.day) else {
            return;
        };
        let saved = self.store.borrow_mut().accept(&accepted);
        self.changed(saved, cx);
    }

    fn undo(&mut self, index: usize, cx: &mut Context<Self>) {
        let list = &self.table.read(cx).delegate().list;
        let Some(key) = list.get(index).map(Finding::key) else {
            return;
        };
        let undone = self.store.borrow().undo_accepted(list.quarter(), &key);
        self.changed(undone, cx);
    }

    /// Remembers that a high discount is right, or takes that back.
    fn confirm(&mut self, index: usize, confirmed: bool, cx: &mut Context<Self>) {
        let list = &self.table.read(cx).delegate().list;
        let Some((condition, percent)) = list.discount(index) else {
            return;
        };
        let result = if confirmed {
            let discount = [(condition, percent)];
            self.store.borrow_mut().save_discounts(&discount)
        } else {
            self.store.borrow().forget_discount(&condition, percent)
        };
        if result.is_ok() {
            self.table.update(cx, |table, _| {
                table.delegate_mut().list.set_confirmed(index, confirmed);
            });
        }
        self.changed(result, cx);
    }

    /// Shows what the database has after a change.
    fn changed(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        match result.and_then(|()| self.store.borrow().accepted()) {
            Ok(accepted) => {
                self.error = None;
                self.selected = None;
                self.table.update(cx, |table, cx| {
                    let findings = table.delegate_mut();
                    findings.list.set_accepted(accepted);
                    findings.refresh();
                    table.clear_selection(cx);
                    table.refresh(cx);
                });
            }
            Err(error) => {
                error!(error = format!("{error:#}"), "the check page failed");
                self.error = Some(format!("{error:#}").into());
            }
        }
        cx.notify();
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let findings = self.table.read(cx).delegate();
        let shown = findings.tab();
        let quarter = text::quarter(findings.list.quarter());
        let tabs: Vec<_> = FindingTab::ALL
            .into_iter()
            .enumerate()
            .map(|(index, tab)| {
                let name = match tab {
                    FindingTab::Affects => "Affects a condition",
                    FindingTab::Unusual => "Unusual entries",
                    FindingTab::Outdated => "Data out of date",
                    FindingTab::Harmless => "Harmless",
                    FindingTab::Accepted => "Accepted",
                };
                let count = findings.list.shown(tab).len();
                Button::new(("check-tab", index))
                    .ghost()
                    .label(format!("{name}  {count}"))
                    .selected(tab == shown && !self.shows_changes)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_tab(tab, cx)))
            })
            .collect();
        let changes = Button::new("check-changes")
            .ghost()
            .label(format!("Changes  {}", self.changes.read(cx).count(cx)))
            .selected(self.shows_changes)
            .on_click(cx.listener(|this, _, _, cx| {
                this.shows_changes = true;
                cx.notify();
            }));
        h_flex()
            .gap_4()
            .child(
                Button::new("check-back")
                    .ghost()
                    .label("← Files")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
            )
            .child(h_flex().gap_1().children(tabs).child(changes))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{quarter} · {}", files::file_name(&self.path))),
            )
    }

    fn panel(&self, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let list = &self.table.read(cx).delegate().list;
        let Some((index, finding)) = self
            .selected
            .and_then(|index| Some((index, list.get(index)?)))
        else {
            return v_flex()
                .p_4()
                .text_color(muted)
                .child("Select a finding to see where it shows and what to do.");
        };
        let words = words(finding);
        let head = v_flex()
            .p_4()
            .gap_3()
            .child(div().text_base().child(words.title))
            .child(words.why)
            .child(div().text_color(muted).child(words.advice));
        if finding.is_by_condition() {
            return head.child(self.conditions(index, finding, cx));
        }
        let settle = if list.discount(index).is_some() {
            let confirmed = list.is_confirmed(index);
            let label = if confirmed {
                "Take back"
            } else {
                "Matches the contract"
            };
            h_flex().child(
                Button::new("check-confirm")
                    .label(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.confirm(index, !confirmed, cx);
                    })),
            )
        } else {
            decision(
                list.standing(finding),
                list.quarter(),
                &self.reason,
                cx.listener(move |this, _, _, cx| this.accept(index, cx)),
                cx.listener(move |this, _, _, cx| this.undo(index, cx)),
                cx,
            )
        };
        let more = finding.places.len().saturating_sub(MOST_PLACES);
        let places: Vec<_> = finding.places.iter().take(MOST_PLACES).map(place).collect();
        head.child(settle)
            .child(v_flex().gap_2().children(places))
            .when(more > 0, |panel| panel.child(format!("… and {more} more")))
    }
}

/// A place: its cell, what it is about and what it shows.
fn place(place: &Place) -> Div {
    let cell = if place.cell.is_empty() {
        place.sheet.clone()
    } else {
        format!("{} {}", place.sheet, place.cell)
    };
    v_flex()
        .child(
            h_flex()
                .gap_3()
                .items_start()
                .child(div().flex_none().child(cell))
                .child(div().flex_1().min_w_0().child(place.shows.clone())),
        )
        .when(!place.about.is_empty(), |line| {
            line.child(div().opacity(0.7).child(place.about.clone()))
        })
}

impl Render for CheckPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_first = self.first_discounts
            && !self.shows_changes
            && self.table.read(cx).delegate().tab() == FindingTab::Unusual;
        let error = self.error.clone().map(|error| {
            div()
                .id("check-error")
                .test_support()
                .child(Alert::error("check-error-text", error))
        });
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(self.header(cx))
            .children(error)
            .children(shows_first.then(|| {
                div()
                    .id("check-first-discounts")
                    .test_support()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "The discounts of this copy count as known. From the next copy on, new or \
                         changed discounts above 5% are listed here.",
                    )
            }))
            .children(self.shows_sources(cx).then(|| self.source_section(cx)))
            .child(if self.shows_changes {
                self.changes.clone().into_any_element()
            } else {
                let table = DataTable::new(&self.table).accessibility_label("Findings");
                beside(table, "check-panel", self.panel(cx), cx).into_any_element()
            })
    }
}

/// Adds findings for high discounts that are new or changed, and remembers the
/// others. Returns true if none were known before.
fn compare_discounts(store: &SharedStore, check: &mut Check) -> Result<bool> {
    let mut store = store.borrow_mut();
    let known = store.known_discounts()?;
    let remember = check.compare_discounts(&known);
    store.save_discounts(&remember)?;
    Ok(known.is_empty() && !remember.is_empty())
}

/// Remembers a checked copy; returns its number and all copies.
fn remember(
    store: &SharedStore,
    name: &str,
    today: Today,
    snapshot: &Snapshot,
) -> Result<(i64, Vec<CheckedCopy>)> {
    let mut store = store.borrow_mut();
    let own = store.save_copy(name, today.day, snapshot)?;
    Ok((own, store.copies()?))
}
