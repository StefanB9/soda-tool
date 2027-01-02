//! What the page shows about the selected line.

use gpui_kit::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
};
use soda_core::{EntryField, EntryProblem, EntrySheet, PastedCell};
use soda_store::SavedEntry;

use super::{EntriesView, table::shown};
use crate::{
    entries::{EntryItem, EntryStatus},
    text,
    ticket_link::new_value,
};

/// The problems in words, with everything that is missing in one line.
fn problem_lines(problems: &[EntryProblem]) -> Vec<String> {
    let mut missing = Vec::new();
    let mut lines = Vec::new();
    for problem in problems {
        match problem {
            EntryProblem::Missing(field) => missing.push(field.name()),
            other => lines.push(other.to_string()),
        }
    }
    if !missing.is_empty() {
        lines.insert(0, format!("Missing: {}.", missing.join(", ")));
    }
    lines
}

impl EntriesView {
    /// The selected line.
    pub(super) fn panel(&self, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let nothing = |text: &'static str| v_flex().p_4().text_color(muted).child(text);
        let list = self.list(cx);
        match self.selected {
            None if self.table.read(cx).delegate().shows_drafts() => nothing(
                "Select a draft that was signed. The app proposes which row counts from now on.",
            ),
            None if let Some(rows) = self.contract_rows(cx) => v_flex().p_4().child(rows),
            None => nothing(
                "Select a line. New rows come from a contract's condition without a row, or start \
                 empty.",
            ),
            Some(item @ EntryItem::Change(index)) => {
                let Some(plan) = list.change(index) else {
                    return nothing("This line is gone.");
                };
                let place = list.resolve(plan).map_or_else(
                    || "The workbook has no such row.".to_owned(),
                    |change| {
                        let old = change.old.to_string();
                        let old = if old.is_empty() { "empty" } else { &old };
                        format!("Row {}, now {old}", change.row)
                    },
                );
                let new = match (list.resolve(plan), list.book()) {
                    (Some(change), Ok(book)) => book.linked(change.column, change.new),
                    _ => plan.new.clone(),
                };
                let new = new_value("entries-open-change", new);
                v_flex()
                    .p_4()
                    .gap_3()
                    .child(
                        div()
                            .text_base()
                            .child(format!("{} · {}", plan.id, plan.header)),
                    )
                    .child(div().text_color(muted).child(place))
                    .child(h_flex().gap_1().child("Change it to:").child(new))
                    .child(
                        "The file lists it under \"Changes\". It leaves this list once a workbook \
                         with the new value is opened here.",
                    )
                    .child(h_flex().child(Self::remove_button(item, cx)))
            }
            Some(EntryItem::Signed(index)) => match list.signed().get(index) {
                Some(signed) => self.signed_panel(signed, cx),
                None => nothing("This line is gone."),
            },
            Some(EntryItem::Dropped(index)) => self
                .deleted_panel(index, cx)
                .unwrap_or_else(|| nothing("This line is gone.")),
            Some(EntryItem::Draft(index)) => self
                .draft_panel(index, cx)
                .unwrap_or_else(|| nothing("This line is gone.")),
            Some(EntryItem::Entry(id)) => match (&self.form, list.entry(id)) {
                (Some(form), Some(entry)) => {
                    let head = self.head(entry, cx);
                    let get = |field| entry.draft.get(field).unwrap_or_default();
                    let is_draft = get(EntryField::Signed) == "no";
                    let replaced = is_draft.then(|| {
                        let ticket = get(EntryField::Ticket);
                        self.replaced_part(get(EntryField::Supplier), ticket, cx)
                    });
                    v_flex()
                        .p_4()
                        .gap_3()
                        .child(head)
                        .children(replaced.flatten())
                        .child(form.view(entry, list, cx))
                }
                _ => nothing("This line is gone."),
            },
        }
    }

    /// The rows that the contract shown does not have.
    fn contract_rows(&self, cx: &Context<Self>) -> Option<Div> {
        let contract = self.contract.as_ref()?;
        self.dropped_part(&contract.supplier, cx)
    }

    pub(super) fn remove_button(item: EntryItem, cx: &Context<Self>) -> Button {
        Button::new("entries-remove")
            .ghost()
            .label("Remove")
            .on_click(cx.listener(move |this, _, _, cx| this.remove(item, cx)))
    }

    /// What is wrong or unusual, and the button to confirm.
    fn head(&self, entry: &SavedEntry, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted, warning, danger) = (theme.muted_foreground, theme.warning, theme.danger);
        let list = self.list(cx);
        let id = entry.id;
        let status = list.status(entry);
        let check = list.check(entry);
        let name = entry.draft.get(EntryField::Description);
        let state = match (status, &entry.written) {
            (EntryStatus::InWorkbook, _) => {
                "The workbook has this condition, so it can leave the list.".to_owned()
            }
            (EntryStatus::Differs, _) => "The workbook does not have it as the app wrote it. \
                                          Correct the cells there, save it and load it again. If \
                                          the workbook is right, say so here."
                .to_owned(),
            (EntryStatus::Written, Some((file, day))) => format!(
                "Written to {file} on {}. A change here puts it into the next file again.",
                text::day(*day)
            ),
            (EntryStatus::Ready, _) => "Confirmed for the next file.".to_owned(),
            _ => "Compare every field with the contract, then confirm.".to_owned(),
        };
        let is_open = matches!(
            status,
            EntryStatus::Unfinished(_) | EntryStatus::Unconfirmed
        );
        let is_there = matches!(status, EntryStatus::InWorkbook | EntryStatus::Differs);
        let (problems, hints) = if is_there {
            (Vec::new(), Vec::new())
        } else {
            (check.problems, check.hints)
        };
        let confirm = is_open.then(|| {
            Button::new("entries-confirm")
                .primary()
                .label("Everything is right")
                .disabled(status != EntryStatus::Unconfirmed)
                .on_click(cx.listener(move |this, _, _, cx| this.confirm(id, cx)))
        });
        let differences = list.differences(entry);
        let accept = (status == EntryStatus::Differs).then(|| {
            Button::new("entries-accept")
                .label("The workbook is right")
                .on_click(cx.listener(move |this, _, _, cx| this.accept(id, cx)))
        });
        v_flex()
            .gap_2()
            .child(
                div()
                    .text_base()
                    .child(name.unwrap_or("New condition").to_owned()),
            )
            .child(div().text_color(muted).child(state))
            .children(
                problem_lines(&problems)
                    .into_iter()
                    .map(|line| div().text_color(danger).child(line)),
            )
            .children((!differences.is_empty()).then(|| difference_lines(&differences, cx)))
            .children(
                hints
                    .iter()
                    .map(|one| div().text_color(warning).child(one.to_string())),
            )
            .child(
                h_flex()
                    .gap_2()
                    .children(confirm)
                    .children(accept)
                    .children(self.copy_button(entry, cx).map(Sizable::small))
                    .child(Self::remove_button(EntryItem::Entry(id), cx).small()),
            )
    }
}

/// Every cell that differs: where it is, what was written and what is there.
fn difference_lines(cells: &[PastedCell], cx: &App) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let lines = cells.iter().map(|cell| {
        let sheet = match cell.sheet {
            EntrySheet::Conditions => "",
            EntrySheet::Figures => "Manual Entries, ",
        };
        let texts = cell.row.map_or_else(
            || ("the line is missing".to_owned(), None),
            |row| {
                let found = format!("Workbook: {}", shown(&cell.found));
                (format!("row {row}"), Some(found))
            },
        );
        let (place, found) = texts;
        v_flex()
            .py_1()
            .border_b_1()
            .border_color(theme.border)
            .child(format!("{} ({sheet}{place})", cell.header))
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(format!("Written: {}", shown(&cell.expected))),
            )
            .children(found.map(|found| div().text_color(theme.danger).child(found)))
    });
    v_flex()
        .id("entries-differences")
        .test_support()
        .children(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_problem_lines_join_what_is_missing() {
        let problems = [
            EntryProblem::Missing(EntryField::Kind),
            EntryProblem::PeriodOrder,
            EntryProblem::Missing(EntryField::From),
        ];
        let lines = problem_lines(&problems);
        let expected = [
            "Missing: Kind, Valid from.",
            "The period ends before it starts.",
        ];
        assert_eq!(lines, expected);
        assert_eq!(problem_lines(&[]), Vec::<String>::new());
    }
}
