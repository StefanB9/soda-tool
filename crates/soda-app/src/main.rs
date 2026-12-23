//! The soda desktop app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod log;
mod trial;

use gpui_kit::{
    AppContext, Bounds, TaskExt as _, TitlebarOptions, WindowBounds, WindowOptions,
    component::Theme, px, size,
};
use tracing::info;

use crate::trial::Trial;

fn main() {
    // Without a log the app still runs; the window says what went wrong.
    let log = match log::app_dir(|name| std::env::var(name).ok()) {
        Some(dir) => match log::init(&dir) {
            Ok(path) => format!("Log: {}", path.display()),
            Err(error) => format!("No log: {error:#}"),
        },
        None => "No log: the local application data folder is unknown".to_owned(),
    };
    info!(version = env!("CARGO_PKG_VERSION"), "starting");
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::sync_system_appearance(None, cx);
            let bounds = Bounds::centered(None, size(px(800.), px(450.)), cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("soda".into()),
                    ..TitlebarOptions::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..WindowOptions::default()
            };
            gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Trial::new(log)))
                .detach_and_log_err(cx);
        });
}
