//! The window that says that the app crashed.

use std::path::PathBuf;

use anyhow::Result;
use gpui_kit::{
    AppContext, Bounds, Context, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, TaskExt as _, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
    base::TestSupportExt,
    component::{
        ActiveTheme, Theme,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div, px, size,
};

use super::start;
use crate::log;

/// The window's content.
pub(crate) struct CrashPage {
    reason: SharedString,
    /// The app's folder, if it is known.
    dir: Option<PathBuf>,
    /// Why the app does not start again.
    error: Option<SharedString>,
}

impl CrashPage {
    pub(crate) fn new(reason: String, dir: Option<PathBuf>) -> Self {
        Self {
            reason: reason.into(),
            dir,
            error: None,
        }
    }

    fn restart(&mut self, result: Result<()>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => cx.quit(),
            Err(error) => {
                self.error = Some(format!("{error:#}").into());
                cx.notify();
            }
        }
    }
}

impl Render for CrashPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let log = self.dir.as_deref().map(log::current).map(|log| {
            Button::new("crash-log")
                .label("Open log folder")
                .on_click(move |_, _, cx| cx.reveal_path(&log))
        });
        let theme = cx.theme();
        v_flex()
            .size_full()
            .p_6()
            .gap_4()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .child(div().text_xl().child("Baking SODA has crashed"))
            .child("What you saved is still there. Only what you were typing is lost.")
            .child(
                div()
                    .id("crash-reason")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .text_color(theme.muted_foreground)
                    .child(self.reason.clone()),
            )
            .children(
                self.error
                    .clone()
                    .map(|error| div().text_color(theme.danger).child(error)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("crash-restart")
                            .primary()
                            .label("Start again")
                            .on_click(cx.listener(|this, _, _, cx| this.restart(start(&[]), cx))),
                    )
                    .children(log)
                    .child(
                        Button::new("crash-close")
                            .label("Close")
                            .on_click(|_, _, cx| cx.quit()),
                    ),
            )
    }
}

/// Shows the window until the user closes it.
pub(crate) fn show(reason: String, dir: Option<PathBuf>) {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::sync_system_appearance(None, cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Baking SODA has crashed".into()),
                    ..TitlebarOptions::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(620.), px(300.)),
                    cx,
                ))),
                ..WindowOptions::default()
            };
            gpui_kit::open_window(options, cx, move |_, cx| {
                cx.new(|_| CrashPage::new(reason, dir))
            })
            .detach_and_log_err(cx);
        });
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;
    use gpui_kit::{TestAppContext, base::Root, test::TestWindowExt};

    use super::*;

    fn crash_page_shows_its_buttons(cx: &mut TestAppContext) -> Result<()> {
        for dir in [Some(PathBuf::from("soda")), None] {
            let has_log = dir.is_some();
            cx.update(gpui_kit::init);
            let window = cx.open_window(size(px(620.), px(300.)), |window, cx| {
                let page = cx.new(|_| CrashPage::new("bad (a.rs:1:2)".to_owned(), dir));
                Root::new(page, window, cx)
            });
            let shown = cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                ["crash-reason", "crash-restart", "crash-close", "crash-log"]
                    .map(|id| window.try_find(id).is_some())
            })?;
            anyhow::ensure!(shown == [true, true, true, has_log], "{shown:?}");
        }
        Ok(())
    }

    #[gpui_kit::test]
    fn test_crash_page_shows_its_buttons(cx: &mut TestAppContext) {
        let shown = crash_page_shows_its_buttons(cx).context("the crash page");
        assert!(shown.is_ok(), "{shown:?}");
    }
}
