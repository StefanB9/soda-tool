//! The workbooks of two years next to the same contract.

use std::mem;

use gpui_kit::{
    App, Context, Div, InteractiveElement, ParentElement, Styled, Window,
    base::TestSupportExt,
    component::{ActiveTheme, Selectable, Sizable, button::Button, h_flex},
    div,
};

use super::ContractsPage;
use crate::{
    entries_page::ForYears,
    years::{year_answers, year_button},
};

impl ContractsPage {
    /// The years of the workbooks, if there are two.
    fn years(&self, cx: &App) -> Option<[u16; 2]> {
        let mut years = [self.other.as_ref()?.0.year(), self.list(cx).year()];
        years.sort_unstable();
        Some(years)
    }

    /// The years that the contract is for: what the user chose, then those in
    /// which its ticket has rows, then what the contract says. Empty if nobody
    /// knows.
    fn needed(&self, cx: &App) -> Vec<u16> {
        let Some(years) = self.years(cx) else {
            return Vec::new();
        };
        if let Some(chosen) = &self.chosen {
            return chosen.clone();
        }
        let with = |is_needed: &dyn Fn(u16) -> bool| -> Vec<u16> {
            years.into_iter().filter(|year| is_needed(*year)).collect()
        };
        if let Some((key, notes)) = &self.ticket {
            let said = with(&|year| notes.years.get(&year).is_some_and(|own| own.is_needed));
            if !said.is_empty() {
                return said;
            }
            let views = [Some(&self.entries), self.other.as_ref().map(|(_, own)| own)];
            let rows = with(&|year| {
                let mut lists = views.iter().flatten().map(|view| view.read(cx).list(cx));
                lists.any(|list| {
                    list.year() == year && list.book().is_ok_and(|book| book.has_ticket(key))
                })
            });
            if !rows.is_empty() {
                return rows;
            }
        }
        let contract = self.list(cx).contract();
        contract.map_or_else(Vec::new, |contract| {
            with(&|year| contract.is_for(year) == Some(true))
        })
    }

    /// The workbooks that new rows are for.
    pub(super) fn for_years(&self, cx: &App) -> ForYears {
        if self.needed(cx).len() > 1 {
            let contract = self.list(cx).contract().cloned();
            ForYears::Both(contract.map(Box::new))
        } else {
            ForYears::Shown
        }
    }

    /// The ticket needs rows in the years that were entered.
    pub(super) fn remember_years(&mut self, cx: &mut Context<Self>) {
        let Some(years) = self.years(cx) else {
            return;
        };
        let mut needed = self.needed(cx);
        needed.push(self.list(cx).year());
        self.change_ticket(|notes| notes.set_needed(&years, &needed), cx);
    }

    /// Shows the workbook of the year that the contract is for, if it is only
    /// one.
    pub(super) fn show_only_year(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let [year] = self.needed(cx).as_slice() {
            self.show_year(*year, window, cx);
        }
    }

    /// Compares the contract with the workbook of another year.
    pub(crate) fn show_year(&mut self, year: u16, window: &mut Window, cx: &mut Context<Self>) {
        let is_other = |(list, _): &mut (_, _)| crate::contracts::ContractList::year(list) == year;
        let Some((mut list, entries)) = self.other.take_if(is_other) else {
            return;
        };
        list.show(self.list(cx).current());
        self.change_table(cx, |items| {
            mem::swap(&mut items.list, &mut list);
            items.refresh();
        });
        let entries = mem::replace(&mut self.entries, entries);
        self.other = Some((list, entries));
        // Both years share the supplier and whether the contract is signed.
        self.changed(Ok(()), cx);
        self.renew_supplier(window, cx);
        if self.shows_entries {
            self.show_entries(cx);
        }
    }

    fn choose_years(&mut self, needed: Vec<u16>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(years) = self.years(cx) {
            self.change_ticket(|notes| notes.set_needed(&years, &needed), cx);
        }
        self.chosen = Some(needed);
        self.show_only_year(window, cx);
        cx.notify();
    }

    /// The buttons for the workbook that is shown.
    pub(super) fn year_switch(&self, cx: &Context<Self>) -> Option<Div> {
        let shown = self.list(cx).year();
        let buttons = self.years(cx)?.map(|year| {
            year_button("contracts-year", year, year == shown)
                .on_click(cx.listener(move |this, _, window, cx| this.show_year(year, window, cx)))
        });
        Some(h_flex().gap_1().children(buttons))
    }

    /// For which years the contract is.
    pub(super) fn years_line(&self, cx: &Context<Self>) -> Option<Div> {
        let years = self.years(cx)?;
        self.list(cx).contract()?;
        let needed = self.needed(cx);
        let answers = year_answers(years).into_iter().enumerate();
        let answers = answers.map(|(index, (name, own))| {
            Button::new(("contracts-for", index))
                .small()
                .label(name)
                .selected(own == needed)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_years(own.clone(), window, cx);
                }))
        });
        let answers = h_flex().gap_1().children(answers);
        let theme = cx.theme();
        let (text, color) = match needed.as_slice() {
            [] => (
                "The app cannot tell for which year. Please choose.",
                theme.warning,
            ),
            [_] => ("New rows go into the year shown.", theme.muted_foreground),
            _ => (
                "New rows go into both years with the same number.",
                theme.muted_foreground,
            ),
        };
        let note = div().id("contracts-for-note").test_support();
        Some(
            h_flex()
                .gap_3()
                .child("The contract is for")
                .child(answers)
                .child(note.text_color(color).child(text)),
        )
    }
}
