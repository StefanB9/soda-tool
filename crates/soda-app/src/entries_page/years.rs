//! The list of the other year's workbook.

use anyhow::Result;
use gpui_kit::{Context, Entity, component::button::Button};
use soda_core::{Contract, EntryDraft, EntryField};
use soda_store::SavedEntry;
use tracing::error;

use super::EntriesView;

/// The workbooks that new conditions are for.
#[derive(Debug, Clone)]
pub(crate) enum ForYears {
    /// The one that is shown.
    Shown,
    /// Both, with the contract that they come from.
    Both(Option<Box<Contract>>),
}

impl EntriesView {
    /// Lets the lists of two years know of each other.
    pub(crate) fn link<T: 'static>(views: &[Entity<Self>], cx: &mut Context<T>) {
        if let [first, second] = views {
            let (a, b) = (first.downgrade(), second.downgrade());
            first.update(cx, |view, _| view.other = Some(b));
            second.update(cx, |view, _| view.other = Some(a));
        }
    }

    fn other_view(&self) -> Option<Entity<Self>> {
        self.other.as_ref()?.upgrade()
    }

    /// The numbers of each list are used for the other one as well.
    pub(super) fn renew_other(&self, cx: &mut Context<Self>) {
        let Some(other) = self.other_view() else {
            return;
        };
        let year = other.read(cx).list(cx).year();
        match self.store.borrow().entries(year) {
            Ok(saved) => other.update(cx, |view, cx| {
                view.table.update(cx, |table, cx| {
                    table.delegate_mut().set_saved(saved);
                    cx.notify();
                });
                cx.notify();
            }),
            Err(error) => error!(error = format!("{error:#}"), "the other list failed"),
        }
    }

    /// The same conditions for the other year, if they are for both. Those
    /// that are listed there already are left out.
    pub(super) fn for_other_year(
        &self,
        origins: &[String],
        drafts: &[EntryDraft],
        years: &ForYears,
        cx: &Context<Self>,
    ) -> Vec<(u16, String, EntryDraft)> {
        let (ForYears::Both(contract), Some(other)) = (years, self.other_view()) else {
            return Vec::new();
        };
        let other = other.read(cx).list(cx);
        let new = self.list(cx).drafts_for(other, drafts, contract.as_deref());
        let new = origins.iter().zip(new);
        new.filter(|(origin, draft)| !other.has_entry(origin, draft.get(EntryField::Number)))
            .map(|(origin, draft)| (other.year(), origin.clone(), draft))
            .collect()
    }

    /// Enters a condition for the other year as well.
    pub(super) fn copy(&mut self, id: i64, cx: &mut Context<Self>) {
        let entry = self.list(cx).entry(id);
        let Some((origin, draft)) = entry.map(|own| (own.origin.clone(), own.draft.clone())) else {
            return;
        };
        let new = self.for_other_year(&[origin], &[draft], &ForYears::Both(None), cx);
        let saved = new
            .iter()
            .try_for_each(|(year, origin, draft)| -> Result<()> {
                let mut store = self.store.borrow_mut();
                store.add_entry(*year, origin, draft).map(|_| ())
            });
        self.saved(saved, cx);
    }

    /// The button for the other year, unless its list or workbook has the
    /// condition.
    pub(super) fn copy_button(&self, entry: &SavedEntry, cx: &Context<Self>) -> Option<Button> {
        let other = self.other_view()?;
        let other = other.read(cx).list(cx);
        let number = entry.draft.get(EntryField::Number);
        let replaced = entry.draft.get(EntryField::Replaces);
        let book = other.book().ok()?;
        let owner = number.and_then(|number| book.supplier_with(number));
        let has_row =
            owner.is_some() && owner == entry.draft.get(EntryField::Supplier) && replaced != number;
        if other.has_entry(&entry.origin, number) || has_row {
            return None;
        }
        let id = entry.id;
        let button = Button::new("entries-copy")
            .label(format!("Enter it for {} too", other.year()))
            .on_click(cx.listener(move |this, _, _, cx| this.copy(id, cx)));
        Some(button)
    }
}
