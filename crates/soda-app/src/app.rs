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
    open::{OpenScreen, Opened},
    review::{Closed, Review},
};

/// The database, shared by the screens; the window has only one thread.
pub(crate) type SharedStore = Rc<RefCell<Store>>;

/// The window's content.
pub(crate) struct Soda {
    store: SharedStore,
    /// The quarter of the day the app was started.
    today: Quarter,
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
}

impl Soda {
    /// Starts with the choice of files, and with what went wrong before.
    pub(crate) fn new(
        store: Store,
        today: Quarter,
        problem: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = Rc::new(RefCell::new(store));
        let open = cx.new(|_| OpenScreen::new(Rc::clone(&store), today, problem));
        let opened = cx.subscribe_in(&open, window, |this, open, _: &Opened, window, cx| {
            let Some(loaded) = open.update(cx, |open, _| open.take_loaded()) else {
                return;
            };
            let (store, today) = (Rc::clone(&this.store), this.today);
            let review = cx.new(|cx| Review::new(loaded, &store, today, window, cx));
            let closed = cx.subscribe(&review, |this, _, _: &Closed, cx| {
                this.screen = Screen::Open;
                cx.notify();
            });
            this.screen = Screen::Review(review, closed);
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

    fn content(&self) -> AnyElement {
        match &self.screen {
            Screen::Open => self.open.clone().into_any_element(),
            Screen::Review(review, _) => review.clone().into_any_element(),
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
