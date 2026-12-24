//! The soda desktop app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod book;
mod files;
mod log;
mod open;
mod reports;
mod review;
mod session;
mod sheet;
mod text;

use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use gpui_kit::{
    AppContext, Bounds, TaskExt as _, TitlebarOptions, WindowBounds, WindowOptions,
    component::Theme, px, size,
};
use soda_core::Quarter;
use soda_store::Store;
use tracing::{error, info};

use crate::app::Soda;

fn main() -> Result<()> {
    let dir = log::app_dir(|name| std::env::var(name).ok());
    // Without a log the app still runs.
    if let Some(dir) = &dir {
        log::init(dir).ok();
    }
    info!(version = env!("CARGO_PKG_VERSION"), "starting");
    let today = today(SystemTime::now()).context("the computer's date is not usable")?;
    let (store, problem) = match open_store(dir.as_deref()) {
        Ok(store) => (store, None),
        Err(error) => {
            error!(error = format!("{error:#}"), "no database");
            let problem = format!("Your rules and the query are not available: {error:#}");
            (Store::in_memory()?, Some(problem.into()))
        }
    };
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::sync_system_appearance(None, cx);
            let bounds = Bounds::centered(None, size(px(1480.), px(860.)), cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("soda".into()),
                    ..TitlebarOptions::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1000.), px(600.))),
                ..WindowOptions::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| Soda::new(store, today, problem, window, cx))
            })
            .detach_and_log_err(cx);
        });
    Ok(())
}

/// The database in the app's folder.
fn open_store(dir: Option<&Path>) -> Result<Store> {
    let dir = dir.context("the local application data folder is unknown")?;
    Store::open(&dir.join("soda.db"))
}

/// The quarter of a moment.
fn today(now: SystemTime) -> Option<Quarter> {
    let days = now.duration_since(UNIX_EPOCH).ok()?.as_secs() / 86_400;
    Quarter::of_day(u32::try_from(days).ok()?)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn test_today_finds_the_quarter() {
        let moment = UNIX_EPOCH + Duration::from_secs(20_819 * 86_400 - 1);
        assert_eq!(today(moment), Quarter::new(2026, 4));
        assert_eq!(
            today(moment + Duration::from_secs(1)),
            Quarter::new(2027, 1)
        );
        assert_eq!(today(UNIX_EPOCH - Duration::from_secs(1)), None);
    }

    #[test]
    fn test_open_store_needs_a_folder() {
        assert!(open_store(None).is_err());
    }
}
