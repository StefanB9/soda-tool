//! Compares two workbook files part by part.

use std::{
    collections::BTreeSet,
    fmt,
    io::{Cursor, Read},
};

use anyhow::{Context, Result};
use zip::ZipArchive;

use crate::{package::archive, xml::damaged};

/// A part that is not the same in two files.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum PartDifference {
    /// Only the second file has it.
    Added(String),
    /// The content differs.
    Changed(String),
    /// Only the first file has it.
    Removed(String),
}

impl fmt::Display for PartDifference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Added(name) => write!(f, "added {name}"),
            Self::Changed(name) => write!(f, "changed {name}"),
            Self::Removed(name) => write!(f, "removed {name}"),
        }
    }
}

/// The parts whose content differs between two files, sorted by kind and
/// name.
pub fn differing_parts(before: &[u8], after: &[u8]) -> Result<Vec<PartDifference>> {
    let (mut before, mut after) = (archive(before)?, archive(after)?);
    let (old, new) = (names(&mut before)?, names(&mut after)?);
    let mut differences = Vec::new();
    differences.extend(new.difference(&old).cloned().map(PartDifference::Added));
    differences.extend(old.difference(&new).cloned().map(PartDifference::Removed));
    for name in old.intersection(&new) {
        // Equal compressed data means equal content; otherwise look inside.
        if raw(&mut before, name)? != raw(&mut after, name)?
            && content(&mut before, name)? != content(&mut after, name)?
        {
            differences.push(PartDifference::Changed(name.clone()));
        }
    }
    differences.sort();
    Ok(differences)
}

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

fn names(archive: &mut Archive<'_>) -> Result<BTreeSet<String>> {
    (0..archive.len())
        .map(|index| {
            let part = archive.by_index_raw(index).map_err(damaged)?;
            Ok(part.name().map_err(damaged)?.into_owned())
        })
        .collect()
}

/// A part's compressed data, with the method that made it.
fn raw(archive: &mut Archive<'_>, name: &str) -> Result<(zip::CompressionMethod, Vec<u8>)> {
    let index = archive
        .index_for_name(name)
        .with_context(|| format!("{name} is missing"))?;
    let mut part = archive.by_index_raw(index).map_err(damaged)?;
    let mut data = Vec::with_capacity(usize::try_from(part.compressed_size()).unwrap_or(0));
    part.read_to_end(&mut data)
        .with_context(|| format!("cannot read {name}"))?;
    Ok((part.compression(), data))
}

fn content(archive: &mut Archive<'_>, name: &str) -> Result<Vec<u8>> {
    let mut part = archive.by_name(name).map_err(damaged)?;
    let mut data = Vec::with_capacity(usize::try_from(part.size()).unwrap_or(0));
    part.read_to_end(&mut data)
        .with_context(|| format!("cannot read {name}"))?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::test_support::package;

    #[test]
    fn test_differing_parts_finds_every_kind() -> Result<()> {
        let before = package(&[("same", "1"), ("gone", "1"), ("edited", "1")])?;
        let after = package(&[("edited", "2"), ("new", "1"), ("same", "1")])?;
        assert_eq!(
            differing_parts(&before, &after)?,
            [
                PartDifference::Added("new".to_owned()),
                PartDifference::Changed("edited".to_owned()),
                PartDifference::Removed("gone".to_owned()),
            ]
        );
        assert_eq!(differing_parts(&before, &before)?, []);
        assert!(differing_parts(&before, b"no zip").is_err());
        Ok(())
    }

    #[test]
    fn test_part_difference_names_the_part() {
        let name = || "xl/a.xml".to_owned();
        assert_eq!(PartDifference::Added(name()).to_string(), "added xl/a.xml");
        assert_eq!(
            PartDifference::Changed(name()).to_string(),
            "changed xl/a.xml"
        );
        assert_eq!(
            PartDifference::Removed(name()).to_string(),
            "removed xl/a.xml"
        );
    }
}
