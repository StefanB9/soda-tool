//! Reads files that went to accounting before.

use std::{fs, path::PathBuf};

use anyhow::{Context, Result};
use soda_core::{Grid, Layout, PastFile, ServiceCodes, Value};
use soda_excel::Workbook;
use soda_store::{NewOutput, Store};

use crate::{files::file_name, sheet::Sheet};

/// The service file's sheet with the descriptions.
const DESCRIPTION: &str = "description";

/// Files that went to accounting before.
#[derive(Debug, Clone)]
pub(crate) struct PastFiles {
    outputs: Vec<NewOutput>,
    /// Each file's layout; the files are sorted by quarter.
    layouts: Vec<Layout>,
    /// What the files say about the codes; empty where they do not.
    pub(crate) codes: ServiceCodes,
}

impl PastFiles {
    /// Remembers the files, their layouts and codes.
    pub(crate) fn save(&self, store: &mut Store) -> Result<()> {
        let known = store.outputs()?;
        store.save_outputs(&self.outputs)?;
        for (output, layout) in self.outputs.iter().zip(&self.layouts) {
            // The layout of a newer file counts.
            let newer = known
                .iter()
                .any(|known| known.file.kind == output.kind && known.file.quarter > output.quarter);
            if !newer {
                store.save_layout(layout)?;
            }
        }
        let mut codes = store.service_codes()?;
        // What the user typed in stays.
        for (known, found) in [
            (&mut codes.reasons.percent, &self.codes.reasons.percent),
            (&mut codes.reasons.fixed, &self.codes.reasons.fixed),
            (&mut codes.language, &self.codes.language),
        ] {
            if known.is_empty() {
                known.clone_from(found);
            }
        }
        store.save_service_codes(&codes)
    }

    /// How many files there are.
    pub(crate) fn len(&self) -> usize {
        self.outputs.len()
    }
}

/// Reads older files; `day` is today.
pub(crate) fn load_past(paths: &[PathBuf], day: u32) -> Result<PastFiles> {
    let mut files = paths
        .iter()
        .map(|path| {
            fs::read(path)
                .context("cannot read it")
                .and_then(|bytes| past_file(bytes, file_name(path), day))
                .with_context(|| format!("cannot use {}", path.display()))
        })
        .collect::<Result<Vec<_>>>()?;
    files.sort_by_key(|(output, ..)| output.quarter);
    let mut past = PastFiles {
        outputs: Vec::with_capacity(files.len()),
        layouts: Vec::with_capacity(files.len()),
        codes: ServiceCodes::default(),
    };
    for (output, layout, codes) in files {
        past.outputs.push(output);
        past.layouts.push(layout);
        if !codes.reasons.percent.is_empty() {
            past.codes.reasons = codes.reasons;
        }
        if !codes.language.is_empty() {
            past.codes.language = codes.language;
        }
    }
    Ok(past)
}

pub(super) fn past_file(
    bytes: Vec<u8>,
    name: String,
    day: u32,
) -> Result<(NewOutput, Layout, ServiceCodes)> {
    let workbook = Workbook::open(bytes)?;
    let mut found = None;
    let mut codes = ServiceCodes::default();
    for name in workbook.sheet_names() {
        let sheet = Sheet::new(workbook.cells(name)?);
        if name == DESCRIPTION {
            if let Value::Text(language) = sheet.content(1, 1).value {
                codes.language = language;
            }
        } else if found.is_none() {
            found = PastFile::read(name, &sheet)
                .with_context(|| format!("cannot use the sheet \"{name}\""))?;
        }
    }
    let past = found.context("it is neither a price reduction file nor a service file")?;
    codes.reasons = past.reasons.unwrap_or_default();
    let last = past.billed.iter().map(|line| line.quarter).max();
    let output = NewOutput {
        name,
        kind: past.layout.kind,
        quarter: last.context("it has no lines")?,
        day,
        lines: past.billed,
    };
    Ok((output, past.layout, codes))
}
