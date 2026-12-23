//! A trial window: shows that this computer can run the app at all, before
//! the real screens are built.

use std::path::Path;

use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Render,
    SharedString, Styled, Window,
    base::TestSupportExt,
    component::{
        ActiveTheme,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
};
use tracing::{error, info};

/// The trial window's content.
#[derive(Debug)]
pub(crate) struct Trial {
    clicks: usize,
    /// What came of choosing a file.
    file: SharedString,
    /// Where the log is, or why there is none.
    log: SharedString,
}

impl Trial {
    /// A trial that shows `log` as the state of the log file.
    pub(crate) fn new(log: impl Into<SharedString>) -> Self {
        Self {
            clicks: 0,
            file: "No file chosen yet".into(),
            log: log.into(),
        }
    }

    fn choose_file(cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let text = match answer.await {
                Ok(Ok(Some(paths))) => paths.first().map(|path| read_result(path)),
                Ok(Ok(None)) => None,
                Ok(Err(error)) => Some(format!("The file window failed: {error:#}")),
                Err(error) => Some(format!("The file window failed: {error}")),
            };
            let Some(text) = text else { return };
            info!(result = %text, "chose a file");
            let shown = this.update(cx, |this, cx| {
                this.file = text.into();
                cx.notify();
            });
            if let Err(error) = shown {
                error!(%error, "the window closed before the answer");
            }
        })
        .detach();
    }
}

/// Reads the file at `path` and says how that went.
fn read_result(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    match std::fs::read(path) {
        Ok(bytes) => format!("Read {name}: {} bytes", bytes.len()),
        Err(error) => format!("Cannot read {name}: {error}"),
    }
}

impl Render for Trial {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clicks = format!("Clicks: {}", self.clicks);
        v_flex()
            .size_full()
            .p_8()
            .gap_6()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .id("trial-works")
                    .text_2xl()
                    .child("soda runs on this computer")
                    .test_support(),
            )
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        Button::new("trial-click")
                            .primary()
                            .label("Click me")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clicks += 1;
                                cx.notify();
                            })),
                    )
                    .child(clicks),
            )
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        Button::new("trial-file")
                            .label("Choose a file")
                            .on_click(cx.listener(|_, _, _, cx| Self::choose_file(cx))),
                    )
                    .child(self.file.clone()),
            )
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.log.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext, TestAppContext, base::Root, px, size, test::TestWindowExt};

    use super::{Trial, read_result};

    #[gpui_kit::test]
    fn test_trial_counts_clicks(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let mut view = None;
        let window = cx.open_window(size(px(800.), px(500.)), |window, cx| {
            let trial = cx.new(|_| Trial::new("log"));
            view = Some(trial.clone());
            Root::new(trial, window, cx)
        });
        let result = cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("trial-works").is_some(), "no text");
            assert!(window.try_find("trial-click").is_some(), "no button");
            window.click("trial-click", cx);
            window.click("trial-click", cx);
        });
        assert!(result.is_ok(), "{result:?}");
        let clicks = view.map(|view| cx.update(|cx| view.read(cx).clicks));
        assert_eq!(clicks, Some(2));
    }

    #[test]
    fn test_read_result_names_the_file() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(read_result(&manifest).starts_with("Read Cargo.toml: "));
        let missing = manifest.with_file_name("missing.csv");
        assert!(read_result(&missing).starts_with("Cannot read missing.csv: "));
    }
}
