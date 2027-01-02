//! What happens when the app crashes: the reason goes to the log, and a window
//! of its own says so, because the crashed process cannot be trusted.

mod page;
mod running;

use std::{
    env,
    fs::OpenOptions,
    io::Write as _,
    panic,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result};

pub(crate) use self::{page::show, running::Running};
use crate::log;

/// The argument that makes the app show that it crashed, before the reason.
pub(crate) const CRASHED: &str = "--crashed";
/// The argument that makes the app crash, to see what happens then.
pub(crate) const CRASH: &str = "--crash";

/// The reason and the place of a crash.
fn describe(reason: Option<&str>, place: Option<String>) -> String {
    let reason = reason.unwrap_or("unknown reason");
    let place = place.unwrap_or_else(|| "unknown place".to_owned());
    format!("{reason} ({place})")
}

/// Adds a crash to the log.
fn write_down(dir: &Path, text: &str) -> Result<()> {
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log::current(dir))
        .context("cannot open the log")?;
    writeln!(log, "CRASH {} {text}", env!("CARGO_PKG_VERSION")).context("cannot write the log")
}

/// Starts this program once more.
fn start(arguments: &[&str]) -> Result<()> {
    let program = env::current_exe().context("the app cannot find itself")?;
    Command::new(program)
        .args(arguments)
        .spawn()
        .context("the app does not start")?;
    Ok(())
}

/// From now on a crash is written down and shown.
pub(crate) fn report_crashes(dir: Option<PathBuf>) {
    static CRASHING: AtomicBool = AtomicBool::new(false);
    panic::set_hook(Box::new(move |info| {
        // A crash can cause another one.
        if CRASHING.swap(true, Ordering::SeqCst) {
            return;
        }
        let place = info.location().map(ToString::to_string);
        let text = describe(info.payload_as_str(), place);
        // Nobody is left to tell if one of these fails.
        if let Some(dir) = &dir {
            write_down(dir, &text).ok();
            // The window says it already.
            running::forget(dir);
        }
        start(&[CRASHED, &text]).ok();
    }));
}

/// Crashes.
#[expect(clippy::panic, reason = "it is asked for, to see what happens then")]
pub(crate) fn crash() {
    panic!("crash on purpose");
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::book::test_support::TempDir;

    #[test]
    fn test_describe_names_reason_and_place() {
        assert_eq!(
            describe(Some("bad"), Some("a.rs:1:2".to_owned())),
            "bad (a.rs:1:2)"
        );
        assert_eq!(describe(None, None), "unknown reason (unknown place)");
    }

    #[test]
    fn test_write_down_adds_to_the_log() -> Result<()> {
        let dir = TempDir::new("crash-log")?;
        fs::write(log::current(dir.path()), "before\n")?;
        write_down(dir.path(), "bad (a.rs:1:2)")?;
        let text = fs::read_to_string(log::current(dir.path()))?;
        assert!(text.starts_with("before\nCRASH "), "{text}");
        assert!(text.ends_with(" bad (a.rs:1:2)\n"), "{text}");
        Ok(())
    }
}
