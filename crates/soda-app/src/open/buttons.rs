//! What can be done with the chosen files.

use gpui_kit::{
    Context, Div, ParentElement, Styled,
    component::{
        Disableable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
};

use super::{Choice, OpenScreen, Work};

impl OpenScreen {
    /// A button that needs the workbook.
    fn work(
        &self,
        id: &'static str,
        label: &'static str,
        work: Work,
        cx: &Context<Self>,
        start: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Button {
        Button::new(id)
            .label(label)
            .disabled(self.workbook.is_none() || self.is_busy_with_other(work))
            .loading(self.working == Some(work))
            .on_click(cx.listener(move |this, _, _, cx| start(this, cx)))
    }

    /// What is done all year in the first row, the closing in the second.
    pub(super) fn buttons(&self, cx: &Context<Self>) -> Div {
        let has_figures = self.result.is_some() || !self.reports.is_empty();
        let review = self
            .work(
                "open-review",
                "Review figures",
                Work::Review,
                cx,
                Self::load,
            )
            .primary();
        let review = if has_figures {
            review
        } else {
            review.disabled(true)
        };
        let entries = Button::new("open-entries")
            .label("New conditions")
            .disabled(self.workbook.is_none() || self.working.is_some())
            .on_click(cx.listener(|this, _, _, cx| {
                this.ticket = None;
                this.contracts(Vec::new(), cx);
            }));
        let contracts = |this: &mut Self, cx: &mut Context<Self>| {
            this.ticket = None;
            Self::choose(Choice::Contracts, cx);
        };
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(self.work("open-tickets", "Tickets", Work::Tickets, cx, Self::tickets))
                    .child(self.work(
                        "open-contracts",
                        "Contracts…",
                        Work::Contracts,
                        cx,
                        contracts,
                    ))
                    .child(entries)
                    .child(self.work(
                        "open-reporting",
                        "Report tracking",
                        Work::Reporting,
                        cx,
                        Self::reporting,
                    )),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(self.work("open-check", "Check workbook", Work::Check, cx, Self::check))
                    .child(self.work(
                        "open-calculate",
                        "Calculate",
                        Work::Calculate,
                        cx,
                        Self::calculate,
                    ))
                    .child(self.work(
                        "open-outputs",
                        "Files for accounting",
                        Work::Outputs,
                        cx,
                        Self::outputs,
                    ))
                    .child(self.work(
                        "open-accruals",
                        "Accruals",
                        Work::Accruals,
                        cx,
                        Self::accruals,
                    ))
                    .child(review),
            )
    }
}
