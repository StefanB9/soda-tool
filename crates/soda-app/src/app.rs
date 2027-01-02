//! The window's content: the screen being shown.

#[cfg(test)]
mod tests;

use std::{cell::RefCell, rc::Rc};

use anyhow::{Context as _, Result};
use gpui_kit::{
    AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Window,
    base::TestSupportExt,
    component::{ActiveTheme, alert::Alert, v_flex},
    div,
};
use soda_core::Quarter;
use soda_store::Store;

use crate::{
    accruals::AccrualList,
    accruals_page::AccrualsPage,
    calculate_page::CalculatePage,
    check_page::{CheckPage, Rechecked},
    contracts::{ContractList, files::OpenedContracts},
    contracts_page::ContractsPage,
    entries::EntryList,
    files::Checked,
    findings::FindingTab,
    open::{ContractTicket, OpenScreen, Opened, Ready},
    outputs_page::OutputsPage,
    reporting::ReportingList,
    reporting_page::ReportingPage,
    review::{Closed, Review},
    tickets_page::{OpenContract, TicketsPage},
};

/// The database, shared by the screens; the window has only one thread.
pub(crate) type SharedStore = Rc<RefCell<Store>>;

/// The day the app was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Today {
    /// Counted from 1970-01-01.
    pub(crate) day: u32,
    /// Its quarter.
    pub(crate) quarter: Quarter,
}

/// The window's content.
pub(crate) struct Soda {
    store: SharedStore,
    today: Today,
    /// Kept while a review is shown, so that it still knows the files.
    open: Entity<OpenScreen>,
    screen: Screen,
    /// What the user should know while the screen is shown.
    notice: Option<SharedString>,
    _opened: [Subscription; 2],
}

enum Screen {
    Open,
    Review(
        Entity<Review>,
        #[expect(dead_code, reason = "listens while it is kept")] Subscription,
    ),
    Check(
        Entity<CheckPage>,
        #[expect(dead_code, reason = "listen while they are kept")] [Subscription; 2],
    ),
    Calculate(
        Entity<CalculatePage>,
        #[expect(dead_code, reason = "listens while it is kept")] Subscription,
    ),
    Outputs(
        Entity<OutputsPage>,
        #[expect(dead_code, reason = "listens while it is kept")] Subscription,
    ),
    Contracts(
        Entity<ContractsPage>,
        #[expect(dead_code, reason = "listens while it is kept")] Subscription,
    ),
    Accruals(
        Entity<AccrualsPage>,
        #[expect(dead_code, reason = "listens while it is kept")] Subscription,
    ),
    Reporting(
        Entity<ReportingPage>,
        #[expect(dead_code, reason = "listens while it is kept")] Subscription,
    ),
    Tickets(
        Entity<TicketsPage>,
        #[expect(dead_code, reason = "listen while they are kept")] [Subscription; 2],
    ),
}

impl Soda {
    /// Starts with the choice of files, and with what the user should know.
    pub(crate) fn new(
        store: Store,
        today: Today,
        problem: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = Rc::new(RefCell::new(store));
        let open = cx.new(|_| OpenScreen::new(Rc::clone(&store), today.quarter, problem));
        let opened = cx.subscribe_in(&open, window, |this, open, _: &Opened, window, cx| {
            let ready = open.update(cx, |open, _| Some((open.take_ready()?, open.take_ticket())));
            let Some((ready, ticket)) = ready else {
                return;
            };
            match this.screen_of(ready, ticket, window, cx) {
                Ok(screen) => {
                    this.screen = screen;
                    this.notice = open.update(cx, |open, _| open.take_notice());
                    cx.notify();
                }
                Err(error) => open.update(cx, |open, cx| open.report(Err(error), cx)),
            }
        });
        // Contracts of a ticket are read there.
        let working = cx.observe(&open, |this, open, cx| {
            if matches!(this.screen, Screen::Tickets(..)) && open.read(cx).is_working() {
                this.back(cx);
            }
        });
        Self {
            store,
            today,
            open,
            screen: Screen::Open,
            notice: None,
            _opened: [opened, working],
        }
    }

    /// The choice of files.
    pub(crate) fn open_screen(&self) -> &Entity<OpenScreen> {
        &self.open
    }

    /// The database.
    pub(crate) fn store(&self) -> &SharedStore {
        &self.store
    }

    /// Closes the database, so that its file can be replaced. Nothing can be
    /// saved after that.
    pub(crate) fn close_store(&self) -> Result<()> {
        self.store.replace(Store::in_memory()?);
        Ok(())
    }

    /// The page for what was read.
    fn screen_of(
        &self,
        ready: Ready,
        ticket: Option<ContractTicket>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Screen> {
        let (store, today) = (&self.store, self.today);
        Ok(match ready {
            Ready::Review(loaded) => {
                let review = cx.new(|cx| Review::new(*loaded, store, today, window, cx));
                let closed = cx.subscribe(&review, |this, _, _: &Closed, cx| this.back(cx));
                Screen::Review(review, closed)
            }
            Ready::Check(checked) => self.check_screen(checked, window, cx),
            Ready::Calculate(book) => {
                let page = cx.new(|cx| CalculatePage::new(book, store, today, window, cx));
                let closed = cx.subscribe(&page, |this, _, _: &Closed, cx| this.back(cx));
                Screen::Calculate(page, closed)
            }
            Ready::Outputs(path, list) => {
                let page = cx.new(|cx| OutputsPage::new(path, *list, store, today, window, cx));
                let closed = cx.subscribe(&page, |this, _, _: &Closed, cx| this.back(cx));
                Screen::Outputs(page, closed)
            }
            Ready::Contracts(opened) => {
                let page = self.contracts_page(*opened, ticket, window, cx)?;
                let closed = cx.subscribe(&page, |this, _, _: &Closed, cx| this.back(cx));
                Screen::Contracts(page, closed)
            }
            Ready::Reporting(reporting) => {
                let list = ReportingList::new(reporting, store.borrow().reporting()?, today.day);
                let page = cx.new(|cx| ReportingPage::new(list, store, today, window, cx));
                let closed = cx.subscribe(&page, |this, _, _: &Closed, cx| this.back(cx));
                Screen::Reporting(page, closed)
            }
            Ready::Tickets(opened) => {
                let page = TicketsPage::open(opened, store, today, window, cx)?;
                let subscriptions = [
                    cx.subscribe(&page, |this, _, _: &Closed, cx| this.back(cx)),
                    cx.subscribe(&page, |this, _, event: &OpenContract, cx| {
                        let ticket = event.0.clone();
                        this.open
                            .update(cx, |open, cx| open.contracts_of(ticket, cx));
                    }),
                ];
                Screen::Tickets(page, subscriptions)
            }
            Ready::Accruals(path, opened) => {
                // Without the postings, amounts could be accrued although
                // they are invoiced.
                let list = AccrualList::open(*opened, &store.borrow())?;
                let page = cx.new(|cx| AccrualsPage::new(path, list, store, today, window, cx));
                let closed = cx.subscribe(&page, |this, _, _: &Closed, cx| this.back(cx));
                Screen::Accruals(page, closed)
            }
        })
    }

    fn contracts_page(
        &self,
        opened: OpenedContracts,
        ticket: Option<ContractTicket>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Entity<ContractsPage>> {
        let (store, today) = (&self.store, self.today);
        let mut opened = opened;
        let last = opened.last.take();
        let mut books: Vec<OpenedContracts> = last.into_iter().map(|last| *last).collect();
        books.push(opened);
        let entries = books.iter().map(|book| book.entries.clone()).collect();
        let entries = EntryList::open_all(entries, &mut store.borrow_mut())?;
        if ticket.as_ref().is_some_and(|ticket| ticket.is_unsigned) {
            let store = store.borrow();
            for file in books.iter().flat_map(|book| &book.files) {
                store.save_contract_signed(&file.name, false)?;
            }
        }
        let mut years = Vec::with_capacity(books.len());
        for (book, entries) in books.into_iter().zip(entries) {
            let decisions = store.borrow().contract_decisions(book.year)?;
            years.push((ContractList::new(book, decisions), entries));
        }
        // The newest year is shown first.
        let shown = years.pop().context("no workbook was opened")?;
        let page = cx.new(|cx| ContractsPage::new(shown, years.pop(), store, today, window, cx));
        page.update(cx, |page, cx| {
            page.set_ticket(ticket.map(|ticket| ticket.key), window, cx)
        })?;
        Ok(page)
    }

    fn check_screen(
        &self,
        checked: Checked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Screen {
        let page = cx.new(|cx| CheckPage::new(checked, &self.store, self.today, window, cx));
        let subscriptions = [
            cx.subscribe(&page, |this, _, _: &Closed, cx| this.back(cx)),
            cx.subscribe_in(&page, window, |this, page, _: &Rechecked, window, cx| {
                let Some(checked) = page.update(cx, |page, _| page.take_rechecked()) else {
                    return;
                };
                this.screen = this.check_screen(checked, window, cx);
                // The user has just chosen files there.
                if let Screen::Check(page, _) = &this.screen {
                    page.update(cx, |page, cx| page.show_tab(FindingTab::Outdated, cx));
                }
                cx.notify();
            }),
        ];
        Screen::Check(page, subscriptions)
    }

    /// Shows the choice of files again.
    fn back(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::Open;
        self.notice = None;
        cx.notify();
    }

    fn content(&self) -> AnyElement {
        match &self.screen {
            Screen::Open => self.open.clone().into_any_element(),
            Screen::Review(review, _) => review.clone().into_any_element(),
            Screen::Check(page, _) => page.clone().into_any_element(),
            Screen::Calculate(page, _) => page.clone().into_any_element(),
            Screen::Outputs(page, _) => page.clone().into_any_element(),
            Screen::Contracts(page, _) => page.clone().into_any_element(),
            Screen::Accruals(page, _) => page.clone().into_any_element(),
            Screen::Reporting(page, _) => page.clone().into_any_element(),
            Screen::Tickets(page, _) => page.clone().into_any_element(),
        }
    }
}

impl Render for Soda {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .child(
                v_flex()
                    .size_full()
                    .children(self.notice.clone().map(|notice| {
                        div()
                            .id("app-notice")
                            .test_support()
                            .flex_none()
                            .px_4()
                            .pt_3()
                            .child(Alert::warning("app-notice-text", notice))
                    }))
                    .child(div().flex_1().min_h_0().child(self.content())),
            )
    }
}
