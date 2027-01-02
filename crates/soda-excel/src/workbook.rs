//! A workbook whose cells can be changed.

use std::{collections::BTreeMap, ops::Range};

use anyhow::{Context, Result};
use quick_xml::{Reader, events::Event};

use crate::{
    cell::{CellRef, CellValue},
    error::ExcelError,
    package::Package,
    queries,
    read::{self, Cells},
    relationships::{Relationship, relationships},
    sheet,
    xml::{Tag, attribute, damaged, position, prefix, with_attribute},
};

const RECALCULATE: &str = "fullCalcOnLoad";
const COMPLETED: &str = "calcCompleted";

/// The workbook part's children that come before `calcPr`, by the schema.
const BEFORE_CALC: [&str; 4] = [
    "sheets",
    "functionGroups",
    "externalReferences",
    "definedNames",
];

/// A cell to change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The sheet's name, exactly as in the workbook.
    pub sheet: String,
    /// The cell.
    pub cell: CellRef,
    /// Its new content.
    pub value: CellValue,
}

/// How far the formulas' saved results can be trusted, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Results {
    /// They belong to what the cells hold.
    Current,
    /// Excel saved the file before it had finished calculating.
    Unfinished,
    /// Cells were changed without Excel, which has not calculated since.
    Stale,
}

/// A workbook file, kept as it was read.
#[derive(Debug, Clone)]
pub struct Workbook {
    package: Package,
    part: String,
    sheets: Vec<Sheet>,
    /// The part with the texts that cells share.
    strings: Option<String>,
}

#[derive(Debug, Clone)]
struct Sheet {
    name: String,
    /// The part with its cells; none for a chart sheet.
    part: Option<String>,
}

impl Workbook {
    /// Reads a workbook's bytes; refuses encrypted, signed and damaged files.
    pub fn open(bytes: Vec<u8>) -> Result<Self> {
        let package = Package::open(bytes)?;
        let part = relationships(&package, "")?
            .into_iter()
            .find(|relationship| relationship.kind == "officeDocument")
            .map(|relationship| relationship.target)
            .ok_or_else(|| ExcelError::Damaged("it has no workbook part".to_owned()))?;
        let links = relationships(&package, &part)?;
        let sheets = sheets(&package, &part, &links)?;
        let strings = links
            .into_iter()
            .find(|link| link.kind == "sharedStrings")
            .map(|link| link.target);
        Ok(Self {
            package,
            part,
            sheets,
            strings,
        })
    }

    /// The sheets' names, in order.
    pub fn sheet_names(&self) -> impl Iterator<Item = &str> {
        self.sheets.iter().map(|sheet| sheet.name.as_str())
    }

    /// The cells of a sheet that hold a value or a formula.
    pub fn cells(&self, sheet: &str) -> Result<Cells> {
        let xml = self.package.text(self.sheet_part(sheet)?)?;
        let strings = match &self.strings {
            Some(part) => read::strings(&self.package.text(part)?)?,
            None => Vec::new(),
        };
        read::cells(&xml, &strings).with_context(|| format!("cannot read {sheet}"))
    }

    /// Whether its formulas' results are up to date.
    pub fn results(&self) -> Result<Results> {
        let xml = self.package.text(&self.part)?;
        let mut reader = Reader::from_str(&xml);
        loop {
            match reader.read_event().map_err(damaged)? {
                Event::Start(tag) | Event::Empty(tag) if tag.local_name().as_ref() == "calcPr" => {
                    let is = |name, values: [&str; 2]| -> Result<bool> {
                        let value = attribute(&tag, name)?;
                        Ok(value.is_some_and(|value| values.contains(&value.trim())))
                    };
                    return Ok(if is(RECALCULATE, ["1", "true"])? {
                        Results::Stale
                    } else if is(COMPLETED, ["0", "false"])? {
                        Results::Unfinished
                    } else {
                        Results::Current
                    });
                }
                Event::Eof => return Ok(Results::Current),
                _ => {}
            }
        }
    }

    /// The program text of the workbook's queries; `None` if it has none.
    pub fn queries(&self) -> Result<Option<String>> {
        queries::queries(&self.package).context("cannot read the queries")
    }

    /// What its pivot tables remember of their data, as the parts' XML. They
    /// keep values that the data no longer has.
    pub fn pivot_memory(&self) -> Result<Vec<String>> {
        let names = self.package.names()?;
        let parts = names.iter();
        parts
            .filter(|name| name.starts_with("xl/pivotCache/pivotCacheDefinition"))
            .map(|name| self.package.text(name))
            .collect()
    }

    /// The file's bytes with every change applied, set to recalculate when
    /// Excel opens it. If one change is refused, none is made.
    pub fn with_changes(&self, changes: &[Change]) -> Result<Vec<u8>> {
        let mut edits: BTreeMap<&str, BTreeMap<CellRef, CellValue>> = BTreeMap::new();
        for change in changes {
            let sheet = edits.entry(&change.sheet).or_default();
            if sheet.insert(change.cell, change.value.clone()).is_some() {
                return Err(ExcelError::Duplicate {
                    sheet: change.sheet.clone(),
                    cell: change.cell,
                }
                .into());
            }
        }
        let mut parts = BTreeMap::new();
        for (name, edits) in edits {
            let part = self.sheet_part(name)?;
            let xml = self.package.text(part)?;
            let patched = sheet::patch(name, &xml, &edits)
                .with_context(|| format!("cannot change {name}"))?;
            parts.insert(part.to_owned(), patched);
        }
        let xml = self.package.text(&self.part)?;
        parts.insert(self.part.clone(), recalculate_on_open(&xml)?);
        self.package.with_parts(&parts)
    }

    fn sheet_part(&self, name: &str) -> Result<&str, ExcelError> {
        self.sheets
            .iter()
            .find(|sheet| sheet.name == name)
            .ok_or_else(|| ExcelError::UnknownSheet(name.to_owned()))?
            .part
            .as_deref()
            .ok_or_else(|| ExcelError::NotAWorksheet(name.to_owned()))
    }
}

fn sheets(package: &Package, part: &str, links: &[Relationship]) -> Result<Vec<Sheet>> {
    let xml = package.text(part)?;
    let mut reader = Reader::from_str(&xml);
    let mut sheets = Vec::new();
    loop {
        match reader.read_event().map_err(damaged)? {
            Event::Start(tag) | Event::Empty(tag) if tag.local_name().as_ref() == "sheet" => {
                let missing = || ExcelError::Damaged("a sheet has no name or link".to_owned());
                let name = attribute(&tag, "name")?.ok_or_else(missing)?.into_owned();
                let mut link = None;
                for attribute in tag.attributes() {
                    let attribute = attribute.map_err(damaged)?;
                    // `r:id`, whatever the prefix; `sheetId` is another thing.
                    if attribute.key.local_name().as_ref() == "id" {
                        link = Some(attribute.value.into_owned());
                    }
                }
                let link = link.ok_or_else(missing)?;
                let target = links
                    .iter()
                    .find(|relationship| relationship.id == link)
                    .ok_or_else(missing)?;
                sheets.push(Sheet {
                    name,
                    part: (target.kind == "worksheet").then(|| target.target.clone()),
                });
            }
            Event::Eof => return Ok(sheets),
            _ => {}
        }
    }
}

/// The workbook part's XML, set to recalculate everything on opening.
fn recalculate_on_open(xml: &str) -> Result<String> {
    let mut reader = Reader::from_str(xml);
    let mut start = 0;
    let mut insert_at = None;
    loop {
        let event = reader.read_event().map_err(damaged)?;
        let end = position(&reader)?;
        let (tag, ending) = match &event {
            Event::Start(tag) => (tag, Tag::Open),
            Event::Empty(tag) => (tag, Tag::Empty),
            Event::End(tag) => {
                if BEFORE_CALC.contains(&tag.local_name().as_ref()) {
                    insert_at = Some((end, prefix(tag.name().0).to_owned()));
                }
                start = end;
                continue;
            }
            Event::Eof => break,
            _ => {
                start = end;
                continue;
            }
        };
        if tag.local_name().as_ref() == "calcPr" {
            let tag = with_attribute(tag, RECALCULATE, Some("1"), ending)?;
            return Ok(splice(xml, start..end, &tag));
        }
        if ending == Tag::Empty && BEFORE_CALC.contains(&tag.local_name().as_ref()) {
            insert_at = Some((end, prefix(tag.name().0).to_owned()));
        }
        start = end;
    }
    let (at, prefix) =
        insert_at.ok_or_else(|| ExcelError::Damaged("the workbook has no sheets".to_owned()))?;
    let tag = format!("<{prefix}calcPr {RECALCULATE}=\"1\"/>");
    Ok(splice(xml, at..at, &tag))
}

fn splice(xml: &str, range: Range<usize>, text: &str) -> String {
    let mut out = String::with_capacity(xml.len() + text.len());
    out.push_str(&xml[..range.start]);
    out.push_str(text);
    out.push_str(&xml[range.end..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{error::ExcelError, package::test_support::package};

    const RELS: &str = r#"<Relationships><Relationship Id="rId9" Type="http://x/extended-properties" Target="docProps/app.xml"/><Relationship Id="rId1" Type="http://x/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    const BOOK: &str = r#"<workbook xmlns:r="r"><sheets><sheet name="A &amp; B" sheetId="1" r:id="rId1"/><sheet name="Chart" sheetId="2" r:id="rId2"/><sheet name="Second" sheetId="3" state="hidden" r:id="rId3"/></sheets><calcPr calcId="1"/></workbook>"#;
    const BOOK_RELS: &str = r#"<Relationships><Relationship Id="rId1" Type="http://x/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://x/chartsheet" Target="chartsheets/sheet1.xml"/><Relationship Id="rId3" Type="http://x/worksheet" Target="/xl/worksheets/sheet2.xml"/></Relationships>"#;
    const SHEET: &str = "<worksheet><sheetData/></worksheet>";

    fn bytes() -> Result<Vec<u8>> {
        package(&[
            ("_rels/.rels", RELS),
            ("xl/workbook.xml", BOOK),
            ("xl/_rels/workbook.xml.rels", BOOK_RELS),
            ("xl/worksheets/sheet1.xml", SHEET),
            ("xl/worksheets/sheet2.xml", SHEET),
            ("xl/chartsheets/sheet1.xml", "<chartsheet/>"),
        ])
    }

    fn change(sheet: &str, cell: &str) -> Result<Change> {
        Ok(Change {
            sheet: sheet.to_owned(),
            cell: cell.parse()?,
            value: CellValue::Number(1.into()),
        })
    }

    fn refusal(changes: &[Change]) -> Result<Option<ExcelError>> {
        Ok(Workbook::open(bytes()?)?
            .with_changes(changes)
            .err()
            .and_then(|error| error.downcast_ref::<ExcelError>().cloned()))
    }

    #[test]
    fn test_workbook_lists_its_sheets() -> Result<()> {
        let book = Workbook::open(bytes()?)?;
        assert_eq!(
            book.sheet_names().collect::<Vec<_>>(),
            ["A & B", "Chart", "Second"]
        );
        Ok(())
    }

    #[test]
    fn test_pivot_memory_has_the_definitions_only() -> Result<()> {
        assert_eq!(Workbook::open(bytes()?)?.pivot_memory()?, [""; 0]);
        let book = Workbook::open(package(&[
            ("_rels/.rels", RELS),
            ("xl/workbook.xml", BOOK),
            ("xl/_rels/workbook.xml.rels", BOOK_RELS),
            ("xl/pivotCache/pivotCacheDefinition1.xml", "<a/>"),
            ("xl/pivotCache/pivotCacheRecords1.xml", "<b/>"),
        ])?)?;
        assert_eq!(book.pivot_memory()?, ["<a/>"]);
        Ok(())
    }

    #[test]
    fn test_results_follow_the_calculation_marks() -> Result<()> {
        let results = |mark: &str| -> Result<Results> {
            let book = BOOK.replace(r#"<calcPr calcId="1"/>"#, mark);
            assert!(!mark.is_empty() || !book.contains("calcPr"));
            Workbook::open(package(&[
                ("_rels/.rels", RELS),
                ("xl/workbook.xml", &book),
                ("xl/_rels/workbook.xml.rels", BOOK_RELS),
            ])?)?
            .results()
        };
        for (mark, expected) in [
            ("", Results::Current),
            (r#"<calcPr calcId="1"/>"#, Results::Current),
            (
                r#"<calcPr fullCalcOnLoad="0" calcCompleted="1"/>"#,
                Results::Current,
            ),
            (
                r#"<calcPr calcId="1" calcCompleted="0"/>"#,
                Results::Unfinished,
            ),
            (
                r#"<calcPr calcCompleted="false"></calcPr>"#,
                Results::Unfinished,
            ),
            (
                r#"<calcPr calcCompleted="0" fullCalcOnLoad="true"/>"#,
                Results::Stale,
            ),
        ] {
            assert_eq!(results(mark)?, expected, "{mark}");
        }
        let filled = Workbook::open(bytes()?)?.with_changes(&[change("Second", "B2")?])?;
        assert_eq!(Workbook::open(filled)?.results()?, Results::Stale);
        Ok(())
    }

    #[test]
    fn test_workbook_changes_the_named_sheets() -> Result<()> {
        let changed = Workbook::open(bytes()?)?
            .with_changes(&[change("A & B", "A1")?, change("Second", "B2")?])?;
        let package = Package::open(changed)?;
        for (part, cell) in [("sheet1", r#"r="A1""#), ("sheet2", r#"r="B2""#)] {
            let text = package.text(&format!("xl/worksheets/{part}.xml"))?;
            assert!(text.contains(cell), "{text}");
        }
        Ok(())
    }

    #[test]
    fn test_workbook_refuses_bad_targets() -> Result<()> {
        assert_eq!(
            refusal(&[change("a & b", "A1")?])?,
            Some(ExcelError::UnknownSheet("a & b".to_owned()))
        );
        assert_eq!(
            refusal(&[change("Chart", "A1")?])?,
            Some(ExcelError::NotAWorksheet("Chart".to_owned()))
        );
        assert_eq!(
            refusal(&[change("Second", "A1")?, change("Second", "A1")?])?,
            Some(ExcelError::Duplicate {
                sheet: "Second".to_owned(),
                cell: "A1".parse()?,
            })
        );
        Ok(())
    }

    #[test]
    fn test_workbook_refuses_a_package_without_a_workbook() -> Result<()> {
        let error = Workbook::open(package(&[("word/document.xml", "<w/>")])?).err();
        assert!(matches!(
            error.as_ref().and_then(|error| error.downcast_ref()),
            Some(ExcelError::Damaged(_))
        ));
        Ok(())
    }

    #[test]
    fn test_recalculate_on_open_sets_one_flag() -> Result<()> {
        for (before, after) in [
            (
                r#"<workbook><calcPr calcId="1"/></workbook>"#,
                r#"<workbook><calcPr calcId="1" fullCalcOnLoad="1"/></workbook>"#,
            ),
            (
                r#"<workbook><calcPr fullCalcOnLoad="0" calcId="1"></calcPr></workbook>"#,
                r#"<workbook><calcPr fullCalcOnLoad="1" calcId="1"></calcPr></workbook>"#,
            ),
            (
                "<workbook><sheets/><definedNames><definedName>A</definedName></\
                 definedNames><pivotCaches/></workbook>",
                "<workbook><sheets/><definedNames><definedName>A</definedName></\
                 definedNames><calcPr fullCalcOnLoad=\"1\"/><pivotCaches/></workbook>",
            ),
            (
                "<x:workbook><x:sheets></x:sheets></x:workbook>",
                "<x:workbook><x:sheets></x:sheets><x:calcPr fullCalcOnLoad=\"1\"/></x:workbook>",
            ),
        ] {
            assert_eq!(recalculate_on_open(before)?, after);
        }
        assert!(recalculate_on_open("<workbook/>").is_err());
        Ok(())
    }
}
