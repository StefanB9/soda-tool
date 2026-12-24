//! The window's content: the screen being shown.

#[cfg(test)]
mod tests;

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    Styled, Subscription, Window, component::ActiveTheme, div,
};
use soda_core::Quarter;
use soda_store::Store;

use crate::{
    check_page::CheckPage,
    open::{OpenScreen, Opened, Ready},
    review::{Closed, Review},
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
    _opened: Subscription,
}

enum Screen {
    Open,
    Review(
        Entity<Review>,
        #[expect(dead_code, reason = "listens while it is kept")] Subscription,
    ),
    Check(
        Entity<CheckPage>,
        #[expect(dead_code, reason = "listens while it is kept")] Subscription,
    ),
}

impl Soda {
    /// Starts with the choice of files, and with what went wrong before.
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
            let Some(ready) = open.update(cx, |open, _| open.take_ready()) else {
                return;
            };
            let (store, today) = (Rc::clone(&this.store), this.today);
            this.screen = match ready {
                Ready::Review(loaded) => {
                    let review =
                        cx.new(|cx| Review::new(*loaded, &store, today.quarter, window, cx));
                    let closed = cx.subscribe(&review, |this, _, _: &Closed, cx| this.back(cx));
                    Screen::Review(review, closed)
                }
                Ready::Check(checked) => {
                    let page = cx.new(|cx| CheckPage::new(checked, &store, today, window, cx));
                    let closed = cx.subscribe(&page, |this, _, _: &Closed, cx| this.back(cx));
                    Screen::Check(page, closed)
                }
            };
            cx.notify();
        });
        Self {
            store,
            today,
            open,
            screen: Screen::Open,
            _opened: opened,
        }
    }

    /// Shows the choice of files again.
    fn back(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::Open;
        cx.notify();
    }

    fn content(&self) -> AnyElement {
        match &self.screen {
            Screen::Open => self.open.clone().into_any_element(),
            Screen::Review(review, _) => review.clone().into_any_element(),
            Screen::Check(page, _) => page.clone().into_any_element(),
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
            .child(self.content())
    }
}
