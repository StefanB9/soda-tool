//! The numbered steps of the first screen.

use gpui_kit::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};

use super::{Choice, OpenScreen, Work};
use crate::{files, text};

impl OpenScreen {
    pub(super) fn query_step(&self, cx: &mut Context<Self>) -> Div {
        // A broken database shows its error once it is used.
        let has_query = matches!(self.store.borrow().query(), Ok(Some(_)));
        let text = if has_query {
            "Copy it, run it and save the result as a CSV file."
        } else {
            "Copy your query to the clipboard once. The app keeps it on this computer and sets the \
             year for you."
        };
        let copy = self
            .years
            .iter()
            .filter(|_| has_query)
            .enumerate()
            .map(|(index, &year)| {
                Button::new(SharedString::from(format!("open-copy-{year}")))
                    .label(format!("Copy query for {year}"))
                    .when(index == 0, ButtonVariants::primary)
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_query(year, cx)))
            })
            .collect::<Vec<_>>();
        let paste = Button::new("open-paste")
            .label(if has_query {
                "Replace with clipboard"
            } else {
                "Paste query from clipboard"
            })
            .on_click(cx.listener(|this, _, _, cx| this.paste_query(cx)));
        step(
            "1",
            "Query",
            text,
            h_flex().flex_wrap().gap_2().children(copy).child(paste),
            cx,
        )
    }

    pub(super) fn file_step(&self, choice: Choice, cx: &mut Context<Self>) -> Div {
        let (number, title, text, id, paths) = match choice {
            Choice::Result => (
                "2",
                "Query result",
                "The CSV file with the result. Leave it out to fill reports only.",
                "open-result",
                self.result.as_slice(),
            ),
            Choice::Reports => (
                "3",
                "Supplier reports",
                "One or more Excel files from suppliers. Leave them out to fill autoshipments \
                 only.",
                "open-reports",
                self.reports.as_slice(),
            ),
            Choice::Postings => (
                "4",
                "SAP postings",
                "The file with the current SAP postings, for accruals and accounting. The app \
                 keeps it until you choose a newer one.",
                "open-postings",
                [].as_slice(),
            ),
            Choice::Workbook | Choice::LastYear | Choice::Contracts => (
                "5",
                "Workbook copy",
                "A copy of the master file. It stays unchanged. Add last year's copy to work on \
                 tickets and new conditions of both years.",
                "open-workbook",
                self.workbook.as_slice(),
            ),
        };
        let loaded = matches!(choice, Choice::Postings);
        let names: Vec<String> = if loaded {
            let kept = self.postings.iter();
            kept.map(|(name, last)| format!("{name}, up to {}", text::day(*last)))
                .collect()
        } else {
            paths.iter().map(|path| files::file_name(path)).collect()
        };
        let color = if names.is_empty() {
            cx.theme().muted_foreground
        } else {
            cx.theme().foreground
        };
        let is_outdated = loaded && self.is_sap_outdated;
        let removable = !names.is_empty() && matches!(choice, Choice::Result | Choice::Reports);
        let label = if matches!(choice, Choice::Reports) {
            "Add files…"
        } else {
            "Choose file…"
        };
        let buttons = h_flex()
            .gap_3()
            .child(
                Button::new(id)
                    .label(label)
                    .when(loaded, |button| {
                        button
                            .loading(self.working == Some(Work::Postings))
                            .disabled(self.is_busy_with_other(Work::Postings))
                    })
                    .on_click(cx.listener(move |_, _, _, cx| Self::choose(choice, cx))),
            )
            .when(removable, |action| {
                action.child(
                    Button::new(SharedString::from(format!("{id}-remove")))
                        .ghost()
                        .label("Remove")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if matches!(choice, Choice::Reports) {
                                this.reports.clear();
                            } else {
                                this.result = None;
                            }
                            cx.notify();
                        })),
                )
            });
        let is_workbook = matches!(choice, Choice::Workbook);
        let buttons = buttons.children(is_workbook.then(|| self.last_year_buttons(cx)));
        let last_year = self.last_year.as_deref().filter(|_| is_workbook);
        let last_year = last_year.map(|path| format!("Last year: {}", files::file_name(path)));
        // Long names stay below the buttons.
        let action = v_flex().gap_1().child(buttons).child(
            v_flex()
                .text_color(color)
                .when(names.is_empty() && !is_outdated, |list| {
                    list.child("No file chosen")
                })
                .children(is_outdated.then(|| load_again(cx)))
                .children(names.into_iter().map(|name| div().truncate().child(name)))
                .children(last_year.map(|name| div().truncate().child(name))),
        );
        step(number, title, text, action, cx)
    }
}

impl OpenScreen {
    /// The second workbook, which only tickets and new conditions use.
    fn last_year_buttons(&self, cx: &mut Context<Self>) -> Div {
        let remove = self.last_year.is_some().then(|| {
            Button::new("open-last-year-remove")
                .ghost()
                .label("Remove")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.last_year = None;
                    cx.notify();
                }))
        });
        h_flex()
            .gap_1()
            .child(
                Button::new("open-last-year")
                    .label("Last year's…")
                    .on_click(cx.listener(|_, _, _, cx| Self::choose(Choice::LastYear, cx))),
            )
            .children(remove)
    }
}

/// What to do about postings that an older version kept.
fn load_again(cx: &App) -> impl IntoElement + use<> {
    div()
        .id("open-postings-again")
        .test_support()
        .text_color(cx.theme().warning)
        .child("Load the file once more: the app now keeps the posting days.")
}

/// One numbered step.
fn step(
    number: &'static str,
    title: &'static str,
    text: &'static str,
    action: impl IntoElement,
    cx: &Context<OpenScreen>,
) -> Div {
    let theme = cx.theme();
    h_flex()
        .items_start()
        .gap_4()
        .p_3()
        .border_1()
        .border_color(theme.border)
        .rounded(theme.radius_lg)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size_7()
                .rounded_full()
                .bg(theme.secondary)
                .text_color(theme.secondary_foreground)
                .child(number),
        )
        .child(
            v_flex()
                .flex_1()
                // Lets long texts wrap inside the frame.
                .min_w_0()
                .gap_1()
                .child(div().text_base().child(title))
                .child(div().text_color(theme.muted_foreground).child(text)),
        )
        .child(div().w(px(380.)).flex_none().child(action))
}
