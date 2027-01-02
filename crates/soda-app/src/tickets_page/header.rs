//! The lists, the files and the field for older tickets.

use gpui_kit::{
    Context, Div, InteractiveElement, ParentElement, Styled,
    base::TestSupportExt,
    component::{
        ActiveTheme, Disableable, Selectable,
        button::{Button, ButtonVariants},
        h_flex,
        input::Input,
    },
    div,
    prelude::FluentBuilder,
    px,
};

use super::{TicketsPage, files::Work};
use crate::{review::Closed, text, tickets::TicketTab};

impl TicketsPage {
    pub(super) fn header(&self, cx: &Context<Self>) -> Div {
        let lines = self.table.read(cx).delegate();
        let tabs = TicketTab::ALL.into_iter().enumerate().map(|(index, tab)| {
            let name = match tab {
                TicketTab::Enter => "To enter",
                TicketTab::Closed => "Closed",
                TicketTab::Check => "To be checked",
                TicketTab::Findings => "Findings",
                TicketTab::Waiting => "Waiting",
                TicketTab::Done => "Done",
            };
            Button::new(("tickets-tab", index))
                .ghost()
                .label(format!("{name}  {}", lines.count(tab)))
                .selected(tab == lines.tab() && !self.shows_entries)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_tab(tab, window, cx);
                }))
        });
        let lists = self.entries.iter().map(|view| view.read(cx).list(cx));
        let count: usize = lists.map(|list| list.items().len()).sum();
        h_flex()
            .gap_4()
            .child(
                Button::new("tickets-back")
                    .ghost()
                    .label("← Files")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.keep_comment(cx);
                        cx.emit(Closed);
                    })),
            )
            .child(
                h_flex().gap_1().children(tabs).child(
                    Button::new("tickets-new-rows")
                        .ghost()
                        .label(format!("New rows  {count}"))
                        .selected(self.shows_entries)
                        .on_click(cx.listener(|this, _, _, cx| this.show_entries(cx))),
                ),
            )
            .children(self.year_switch(cx).filter(|_| self.shows_entries))
    }

    /// The files that the page reads and writes.
    pub(super) fn bar(&self, cx: &Context<Self>) -> Div {
        let saved = self.list(cx).saved();
        let has_export = saved.export_file.is_some();
        let is_new = saved.last.is_none();
        let button = |id: &'static str, label: &'static str, work: Work| {
            Button::new(id)
                .label(label)
                .loading(self.working == Some(work))
                .disabled(self.working.is_some())
        };
        let export = saved.export_file.as_ref().map_or_else(
            || "No export of the ticket system yet".to_owned(),
            |(name, day)| format!("{name}, read on {}", text::day(*day)),
        );
        let is_typed = !self.number.read(cx).value().trim().is_empty();
        h_flex()
            .gap_2()
            .flex_wrap()
            .child(
                button("tickets-export", "Load export…", Work::Export)
                    .when(!has_export, ButtonVariants::primary)
                    .on_click(cx.listener(|_, _, _, cx| Self::choose(Work::Export, cx))),
            )
            .children(is_new.then(|| {
                button(
                    "tickets-take-over",
                    "Take over tracking file…",
                    Work::TakeOver,
                )
                .when(has_export, ButtonVariants::primary)
                .on_click(cx.listener(|_, _, _, cx| Self::choose(Work::TakeOver, cx)))
            }))
            .children((!saved.tickets.is_empty()).then(|| {
                h_flex()
                    .gap_2()
                    .child(
                        button("tickets-write", "File for colleagues…", Work::Write)
                            .when(self.is_stale, |button| button.disabled(true))
                            .on_click(cx.listener(|this, _, _, cx| this.write(cx))),
                    )
                    .child(
                        button("tickets-checks", "Read checks…", Work::Checks)
                            .on_click(cx.listener(|_, _, _, cx| Self::choose(Work::Checks, cx))),
                    )
            }))
            .children(has_export.then(|| {
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .id("tickets-number")
                            .test_support()
                            .w(px(130.))
                            .child(Input::new(&self.number)),
                    )
                    .child(
                        Button::new("tickets-add")
                            .label("Add")
                            .disabled(!is_typed)
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    )
            }))
            .child(div().text_color(cx.theme().muted_foreground).child(export))
    }
}
