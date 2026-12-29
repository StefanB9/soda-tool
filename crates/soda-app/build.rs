//! Gives `soda.exe` its icon and its name in Windows.

use std::io::{Write, stdout};

use anyhow::{Context, Result};

fn main() -> Result<()> {
    writeln!(stdout(), "cargo::rerun-if-changed=assets/icon.ico")?;
    // Only Windows has resources; elsewhere this does nothing.
    embed_resource::compile("assets/soda.rc", embed_resource::NONE)
        .manifest_optional()
        .context("the icon cannot be put into the app")
}
