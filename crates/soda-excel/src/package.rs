//! The zip package around a workbook's parts.

use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
};

use anyhow::{Context, Result};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{error::ExcelError, xml::damaged};

/// How a compound file starts: an encrypted workbook, or an old `.xls`.
const COMPOUND_FILE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const SIGNATURES: &str = "_xmlsignatures/";

/// A workbook file's parts.
#[derive(Debug, Clone)]
pub(crate) struct Package {
    bytes: Vec<u8>,
}

impl Package {
    /// Checks that the file is a package that may be changed.
    pub(crate) fn open(bytes: Vec<u8>) -> Result<Self> {
        if bytes.starts_with(&COMPOUND_FILE) {
            return Err(ExcelError::Encrypted.into());
        }
        let mut archive = archive(&bytes)?;
        for index in 0..archive.len() {
            let part = archive.by_index_raw(index).map_err(damaged)?;
            if part.encrypted() {
                return Err(ExcelError::Encrypted.into());
            }
            if part.name().map_err(damaged)?.starts_with(SIGNATURES) {
                return Err(ExcelError::Signed.into());
            }
        }
        Ok(Self { bytes })
    }

    /// The names of all parts.
    pub(crate) fn names(&self) -> Result<Vec<String>> {
        let archive = archive(&self.bytes)?;
        archive
            .file_names()
            .map(|name| Ok(name.map_err(damaged)?.into_owned()))
            .collect()
    }

    /// A part's text.
    pub(crate) fn text(&self, name: &str) -> Result<String> {
        String::from_utf8(self.content(name)?)
            .map_err(|error| ExcelError::Damaged(format!("{name}: {error}")).into())
    }

    /// A part's content.
    pub(crate) fn content(&self, name: &str) -> Result<Vec<u8>> {
        let mut archive = archive(&self.bytes)?;
        let mut part = archive
            .by_name(name)
            .map_err(|error| ExcelError::Damaged(format!("{name}: {error}")))?;
        let mut bytes = Vec::with_capacity(usize::try_from(part.size()).unwrap_or(0));
        part.read_to_end(&mut bytes)
            .map_err(|error| ExcelError::Damaged(format!("{name}: {error}")))?;
        Ok(bytes)
    }

    /// The file with some parts replaced. The others are copied in their
    /// compressed form.
    pub(crate) fn with_parts(&self, parts: &BTreeMap<String, String>) -> Result<Vec<u8>> {
        let mut archive = archive(&self.bytes)?;
        for name in parts.keys() {
            if archive.index_for_name(name).is_none() {
                return Err(ExcelError::Damaged(format!("{name} is missing")).into());
            }
        }
        let mut writer = ZipWriter::new(Cursor::new(Vec::with_capacity(self.bytes.len())));
        for index in 0..archive.len() {
            let part = archive.by_index_raw(index).map_err(damaged)?;
            let name = part.name().map_err(damaged)?.into_owned();
            let Some(text) = parts.get(&name) else {
                writer
                    .raw_copy_file(part)
                    .with_context(|| format!("cannot copy {name}"))?;
                continue;
            };
            let mut options = SimpleFileOptions::default();
            if let Some(time) = part.last_modified() {
                options = options.last_modified_time(time);
            }
            writer
                .start_file(&name, options)
                .and_then(|()| Ok(writer.write_all(text.as_bytes())?))
                .with_context(|| format!("cannot write {name}"))?;
        }
        Ok(writer
            .finish()
            .context("cannot finish the file")?
            .into_inner())
    }
}

/// Reads a package's directory.
pub(crate) fn archive(bytes: &[u8]) -> Result<ZipArchive<Cursor<&[u8]>>> {
    Ok(ZipArchive::new(Cursor::new(bytes)).map_err(damaged)?)
}

/// Builds packages for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use std::io::{Cursor, Write};

    use anyhow::Result;
    use zip::{ZipWriter, write::SimpleFileOptions};

    pub(crate) fn package(parts: &[(&str, impl AsRef<[u8]>)]) -> Result<Vec<u8>> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in parts {
            writer.start_file(*name, SimpleFileOptions::default())?;
            writer.write_all(text.as_ref())?;
        }
        Ok(writer.finish()?.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::{test_support::package, *};
    use crate::compare::{PartDifference, differing_parts};

    fn refusal(bytes: Vec<u8>) -> Option<ExcelError> {
        Package::open(bytes)
            .err()
            .and_then(|error| error.downcast_ref::<ExcelError>().cloned())
    }

    #[test]
    fn test_package_reads_a_part() -> Result<()> {
        let package = Package::open(package(&[("a.xml", "<a>ä</a>"), ("b.xml", "<b/>")])?)?;
        assert_eq!(package.text("a.xml")?, "<a>ä</a>");
        assert!(package.text("c.xml").is_err());
        Ok(())
    }

    #[test]
    fn test_package_replaces_only_the_given_parts() -> Result<()> {
        let before = package(&[("a.xml", "<a/>"), ("b.xml", "<b/>"), ("c.xml", "<c/>")])?;
        let parts = BTreeMap::from([("b.xml".to_owned(), "<new/>".to_owned())]);
        let after = Package::open(before.clone())?.with_parts(&parts)?;
        assert_eq!(
            differing_parts(&before, &after)?,
            [PartDifference::Changed("b.xml".to_owned())]
        );
        assert_eq!(Package::open(after)?.text("b.xml")?, "<new/>");
        Ok(())
    }

    #[test]
    fn test_package_refuses_to_replace_a_missing_part() -> Result<()> {
        let package = Package::open(package(&[("a.xml", "<a/>")])?)?;
        let parts = BTreeMap::from([("z.xml".to_owned(), String::new())]);
        assert!(package.with_parts(&parts).is_err());
        Ok(())
    }

    #[test]
    fn test_package_refuses_unsafe_files() -> Result<()> {
        let old_format = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
        assert_eq!(refusal(old_format.to_vec()), Some(ExcelError::Encrypted));
        assert_eq!(
            refusal(package(&[("_xmlsignatures/sig1.xml", "<s/>")])?),
            Some(ExcelError::Signed)
        );
        let mut cut = package(&[("a.xml", "<a/>")])?;
        cut.truncate(cut.len() / 2);
        for broken in [cut, b"plain text".to_vec(), Vec::new()] {
            assert!(matches!(refusal(broken), Some(ExcelError::Damaged(_))));
        }
        Ok(())
    }
}
