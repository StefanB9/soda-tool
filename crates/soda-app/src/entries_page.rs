//! The list of new conditions, with a form for the selected one.

mod form;
mod panel;
mod replaced;
mod sign;
mod table;
mod write;
mod years;

use std::path::PathBuf;

use anyhow::Result;
use gpui_kit::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, WeakEntity, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable,
        alert::Alert,
        button::{Button, ButtonVariants},
        h_flex,
        table::{DataTable, TableEvent, TableState},
        v_flex,
    },
    div,
};
use soda_core::{CellChange, EntryDraft, EntryField, PlannedChange};
use tracing::error;

use self::{form::Form, replaced::Choices, sign::SignForm, table::Lines};
pub(crate) use self::{sign::SignedContract, years::ForYears};
use crate::{
    app::{SharedStore, Today},
    entries::{EntryItem, EntryList},
    panel::beside,
    text,
};

/// What the page says about the last step.
#[derive(Debug, Clone)]
enum Message {
    Error(SharedString),
    Written(PathBuf),
}

/// The list and the form.
pub(crate) struct EntriesView {
    store: SharedStore,
    today: Today,
    /// Holds the list as its data source.
    table: Entity<TableState<Lines>>,
    selected: Option<EntryItem>,
    form: Option<Form>,
    /// The questions about the selected draft.
    sign_form: Option<SignForm>,
    contract: Option<SignedContract>,
    /// What the user chose about rows of an older contract.
    choices: Choices,
    message: Option<Message>,
    writing: bool,
    /// The list of the other year, if both workbooks are open.
    other: Option<WeakEntity<Self>>,
    _selection: Subscription,
}

impl EntriesView {
    /// Everything that is saved.
    pub(crate) fn new(
        list: EntryList,
        store: &SharedStore,
        today: Today,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let table = cx.new(|cx| {
            TableState::new(Lines::new(list), window, cx)
                .col_movable(false)
                .col_selectable(false)
                .sortable(false)
        });
        let selection = cx.subscribe_in(&table, window, |this, table, event, window, cx| {
            if let TableEvent::SelectRow(place) = event
                && let Some(item) = table.read(cx).delegate().at(*place)
                && this.selected != Some(item)
            {
                this.select(item, window, cx);
            }
        });
        Self {
            store: store.clone(),
            today,
            table,
            selected: None,
            form: None,
            sign_form: None,
            contract: None,
            choices: Choices::default(),
            message: None,
            writing: false,
            other: None,
            _selection: selection,
        }
    }

    pub(crate) fn list<'a>(&self, cx: &'a gpui_kit::App) -> &'a EntryList {
        &self.table.read(cx).delegate().list
    }

    /// Shows a line with its form.
    pub(crate) fn select(&mut self, item: EntryItem, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(item);
        let list = self.table.read(cx).delegate().list.clone();
        (self.form, self.sign_form) = match item {
            EntryItem::Entry(id) => (Form::new(id, &list, window, cx), None),
            EntryItem::Draft(index) => (None, SignForm::new(index, &list, window, cx)),
            EntryItem::Change(_) | EntryItem::Signed(_) | EntryItem::Dropped(_) => (None, None),
        };
        cx.notify();
    }

    /// Selects a line in the table too.
    pub(crate) fn show(&mut self, item: EntryItem, window: &mut Window, cx: &mut Context<Self>) {
        self.show_drafts(matches!(item, EntryItem::Draft(_)), cx);
        let place = self.table.read(cx).delegate().place(item);
        if let Some(place) = place {
            self.table
                .update(cx, |table, cx| table.set_selected_row(place, cx));
        }
        self.select(item, window, cx);
    }

    /// Shows what has to be entered with nothing selected.
    pub(crate) fn unselect(&mut self, cx: &mut Context<Self>) {
        self.show_drafts(false, cx);
        self.selected = None;
        self.form = None;
        self.sign_form = None;
        self.table.update(cx, TableState::clear_selection);
        cx.notify();
    }

    /// Shows the drafts of the workbook or what has to be entered.
    fn show_drafts(&mut self, shows_drafts: bool, cx: &mut Context<Self>) {
        if self.table.read(cx).delegate().shows_drafts() == shows_drafts {
            return;
        }
        self.selected = None;
        self.form = None;
        self.sign_form = None;
        self.table.update(cx, |table, cx| {
            table.delegate_mut().show_drafts(shows_drafts);
            table.clear_selection(cx);
            table.refresh(cx);
        });
        cx.notify();
    }

    /// Adds drafts with their contract's conditions and shows the first one.
    pub(crate) fn add(
        &mut self,
        entries: Vec<(String, EntryDraft)>,
        years: &ForYears,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (origins, mut drafts): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        let list = self.list(cx);
        list.reuse_numbers(&mut drafts);
        list.share_numbers(&mut drafts);
        list.fill_numbers(&mut drafts, None);
        let year = list.year();
        let other = self.for_other_year(&origins, &drafts, years, cx);
        let added = {
            let mut store = self.store.borrow_mut();
            let both = origins.iter().zip(&drafts);
            let added = both.map(|(origin, draft)| store.add_entry(year, origin, draft));
            added.collect::<Result<Vec<_>>>().and_then(|added| {
                for (year, origin, draft) in &other {
                    store.add_entry(*year, origin, draft)?;
                }
                Ok(added)
            })
        };
        let first = added.as_ref().ok().and_then(|added| added.first().copied());
        self.saved(added.map(|_| ()), cx);
        if let Some(first) = first {
            self.show(EntryItem::Entry(first), window, cx);
        }
    }

    /// Shows what another page saved.
    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.saved(Ok(()), cx);
    }

    /// Lists cells to change.
    pub(crate) fn add_changes(&mut self, changes: &[CellChange], cx: &mut Context<Self>) {
        let changes: Vec<PlannedChange> = changes.iter().map(PlannedChange::from).collect();
        let year = self.list(cx).year();
        let saved = self.store.borrow_mut().save_entry_changes(year, &changes);
        self.saved(saved, cx);
    }

    /// Saves fields of the condition shown; `None` empties one.
    fn set(&mut self, id: i64, fields: &[(EntryField, Option<&str>)], cx: &mut Context<Self>) {
        let entry = self.list(cx).entry(id);
        let is_known = entry.is_none_or(|entry| {
            let mut fields = fields.iter();
            fields.all(|(field, text)| entry.draft.get(*field) == *text)
        });
        if !is_known {
            let saved = self.store.borrow_mut().save_entry_fields(id, fields);
            self.saved(saved, cx);
        }
    }

    fn confirm(&mut self, id: i64, cx: &mut Context<Self>) {
        // Only this says later that the row was there before.
        let list = self.list(cx);
        let row = list.entry(id).and_then(|entry| list.taken_over(entry));
        if let Some(own) = row.map(|row| row.id().to_owned()) {
            let is_open = list
                .entry(id)
                .is_some_and(|entry| entry.draft.get(EntryField::Replaces).is_none());
            if is_open {
                self.set(id, &[(EntryField::Replaces, Some(&own))], cx);
            }
        }
        let saved = self.store.borrow().confirm_entry(id);
        self.saved(saved, cx);
    }

    /// The user says that the workbook is right where it differs.
    fn accept(&mut self, id: i64, cx: &mut Context<Self>) {
        let saved = self.store.borrow().finish_entry(id);
        self.saved(saved, cx);
    }

    fn remove(&mut self, item: EntryItem, cx: &mut Context<Self>) {
        let year = self.list(cx).year();
        let removed = match item {
            EntryItem::Entry(id) => self.store.borrow_mut().remove_entry(id),
            EntryItem::Change(index) => {
                let Some(change) = self.list(cx).change(index).cloned() else {
                    return;
                };
                self.store
                    .borrow_mut()
                    .remove_entry_changes(year, &[change])
            }
            EntryItem::Dropped(index) => {
                let Some(id) = self.list(cx).dropped_ids().nth(index).map(str::to_owned) else {
                    return;
                };
                self.store.borrow_mut().forget_dropped_rows(year, &[id])
            }
            // Those are taken back.
            EntryItem::Signed(_) | EntryItem::Draft(_) => return,
        };
        self.selected = None;
        self.form = None;
        self.table.update(cx, TableState::clear_selection);
        self.saved(removed, cx);
    }

    /// Shows what the database has after a change.
    fn saved(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        let year = self.list(cx).year();
        match result.and_then(|()| self.store.borrow().entries(year)) {
            Ok(saved) => {
                self.message = None;
                self.renew_other(cx);
                self.table.update(cx, |table, cx| {
                    table.delegate_mut().set_saved(saved);
                    cx.notify();
                });
                cx.notify();
            }
            Err(error) => self.fail(&error, cx),
        }
    }

    fn fail(&mut self, error: &anyhow::Error, cx: &mut Context<Self>) {
        error!(error = format!("{error:#}"), "the new conditions failed");
        self.message = Some(Message::Error(format!("{error:#}").into()));
        cx.notify();
    }

    /// What belongs into a file now.
    fn summary(list: &EntryList) -> String {
        let (rows, changes) = (list.ready().len(), list.changes().len());
        format!(
            "{} and {} for the file",
            text::count(rows, "confirmed row"),
            text::count(changes, "cell to change").replace("cell to changes", "cells to change")
        )
    }
}

impl Render for EntriesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let alert = |id: &'static str, alert: Alert| div().id(id).test_support().child(alert);
        let list = self.list(cx);
        let page = v_flex().size_full().gap_3();
        if let Err(problem) = list.book() {
            let text = format!("New conditions cannot be entered with this workbook: {problem}");
            let own = Alert::error("entries-problem-text", text);
            return page.child(alert("entries-problem", own));
        }
        let is_empty = list.ready().is_empty()
            && list.changes().is_empty()
            && list.signed().is_empty()
            && list.dropped_ids().next().is_none();
        let shows_drafts = self.table.read(cx).delegate().shows_drafts();
        let tabs = [
            ("To enter", false, list.items().len()),
            ("Drafts in the workbook", true, list.drafts().len()),
        ];
        let tabs = tabs.map(|(name, drafts, count)| {
            let id = if drafts {
                "entries-drafts"
            } else {
                "entries-list"
            };
            Button::new(id)
                .ghost()
                .label(format!("{name}  {count}"))
                .selected(shows_drafts == drafts)
                .on_click(cx.listener(move |this, _, _, cx| this.show_drafts(drafts, cx)))
        });
        let summary = Self::summary(list);
        let numbers = list.no_numbers();
        let numbers = numbers.map(|text| {
            let own = Alert::warning("entries-numbers-text", text);
            alert("entries-numbers", own)
        });
        let message = self.message.clone().map(|message| match message {
            Message::Error(error) => {
                alert("entries-error", Alert::error("entries-error-text", error))
            }
            Message::Written(path) => {
                let text = format!(
                    "Written: {}. Follow the steps in its sheet \"Changes\" from top to bottom, \
                     on a copy of the workbook first.",
                    path.display()
                );
                let own = Alert::success("entries-written-text", text);
                alert("entries-written", own)
            }
        });
        let bar = h_flex()
            .gap_3()
            .child(h_flex().gap_1().children(tabs))
            .child(
                Button::new("entries-add")
                    .label("Empty row")
                    .on_click(cx.listener(|this, _, window, cx| {
                        let draft = this.list(cx).book().map(|book| book.empty_draft(""));
                        let draft = draft.unwrap_or_default();
                        this.add(vec![(String::new(), draft)], &ForYears::Shown, window, cx);
                    })),
            )
            .child(
                Button::new("entries-write")
                    .primary()
                    .label("Write file…")
                    .disabled(is_empty)
                    .loading(self.writing)
                    .on_click(cx.listener(|this, _, _, cx| this.write(cx))),
            )
            .child(div().text_color(cx.theme().muted_foreground).child(summary));
        let table = DataTable::new(&self.table).accessibility_label("New conditions");
        let panel = self.panel(cx);
        page.child(bar)
            .children(numbers)
            .children(message)
            .child(beside(table, "entries-panel", panel, cx))
    }
}
