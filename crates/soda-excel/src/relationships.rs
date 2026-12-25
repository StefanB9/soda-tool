//! Links between a package's parts.

use anyhow::Result;
use quick_xml::{Reader, events::Event};

use crate::{
    error::ExcelError,
    package::Package,
    xml::{attribute, damaged},
};

/// A link from one part to another.
pub(crate) struct Relationship {
    pub(crate) id: String,
    /// The last segment of its type.
    pub(crate) kind: String,
    /// The part it points to.
    pub(crate) target: String,
}

/// The relationships of a part, or of the package for "".
pub(crate) fn relationships(package: &Package, part: &str) -> Result<Vec<Relationship>> {
    let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
    let separator = if folder.is_empty() { "" } else { "/" };
    let xml = package.text(&format!("{folder}{separator}_rels/{file}.rels"))?;
    let mut reader = Reader::from_str(&xml);
    let mut found = Vec::new();
    loop {
        match reader.read_event().map_err(damaged)? {
            Event::Start(tag) | Event::Empty(tag)
                if tag.local_name().as_ref() == "Relationship" =>
            {
                let required = |name| -> Result<String> {
                    Ok(attribute(&tag, name)?
                        .ok_or_else(|| ExcelError::Damaged(format!("a link has no {name}")))?
                        .into_owned())
                };
                let kind = required("Type")?;
                found.push(Relationship {
                    id: required("Id")?,
                    kind: kind.rsplit('/').next().unwrap_or_default().to_owned(),
                    target: resolve(folder, &required("Target")?),
                });
            }
            Event::Eof => return Ok(found),
            _ => {}
        }
    }
}

/// The part a target names, seen from `folder`.
fn resolve(folder: &str, target: &str) -> String {
    let mut path: Vec<&str> = Vec::new();
    if !target.starts_with('/') {
        path.extend(folder.split('/'));
    }
    for segment in target.split('/') {
        match segment {
            ".." => {
                path.pop();
            }
            "." => {}
            _ => path.push(segment),
        }
    }
    path.retain(|segment| !segment.is_empty());
    path.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_follows_relative_and_absolute_targets() {
        for (folder, target, part) in [
            ("", "xl/workbook.xml", "xl/workbook.xml"),
            ("xl", "worksheets/sheet1.xml", "xl/worksheets/sheet1.xml"),
            (
                "xl",
                "/xl/worksheets/sheet1.xml",
                "xl/worksheets/sheet1.xml",
            ),
            (
                "xl/worksheets",
                "../tables/./table1.xml",
                "xl/tables/table1.xml",
            ),
        ] {
            assert_eq!(resolve(folder, target), part);
        }
    }
}
