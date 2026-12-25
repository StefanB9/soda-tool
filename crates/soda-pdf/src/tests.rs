use anyhow::{Context, Result};
use lopdf::{
    Dictionary, Document, Object, Stream,
    content::{Content, Operation},
    dictionary,
};
use proptest::prelude::*;

use super::*;

/// How the letter widths of a font are written.
#[derive(Clone, Copy)]
enum Widths {
    /// `first last width`
    Range,
    /// `first [width width …]`
    List,
}

fn op(operator: &str, operands: Vec<Object>) -> Operation {
    Operation::new(operator, operands)
}

/// Letters of the two-byte font: their code is their number in Unicode.
fn wide(text: &str) -> Object {
    Object::string_literal(
        text.encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<u8>>(),
    )
}

/// A page with two fonts: "W" has two bytes per letter, all half as wide as
/// they are high; "S" is a simple one with the same widths.
fn pdf(operations: Vec<Operation>, widths: Widths, form: Vec<Operation>) -> Result<Vec<u8>> {
    let mut doc = Document::with_version("1.7");
    let map = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName \
               /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> \
               <FFFF>\nendcodespacerange\n1 beginbfrange\n<0020> <00FF> <0020>\nendbfrange\n1 \
               beginbfchar\n<00B9> <00B9>\nendbfchar\nendcmap\nCMapName currentdict /CMap \
               defineresource pop\nend\nend\n";
    let map = doc.add_object(Stream::new(dictionary! {}, map.into()));
    let widths = match widths {
        Widths::Range => vec![32.into(), 255.into(), 500.into()],
        Widths::List => vec![32.into(), vec![Object::from(500); 224].into()],
    };
    let letters = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "Test", "W" => widths,
    });
    let two_bytes = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "Test", "Encoding" => "Identity-H",
        "DescendantFonts" => vec![letters.into()], "ToUnicode" => map,
    });
    let simple = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "Test",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 32,
        "Widths" => vec![Object::from(500); 224],
    });
    let fonts = dictionary! { "W" => two_bytes, "S" => simple };
    let form = Content { operations: form }.encode()?;
    let form = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "Matrix" => vec![1.into(), 0.into(), 0.into(), 1.into(), 200.into(), 0.into()],
            "Resources" => dictionary! { "Font" => fonts.clone() },
        },
        form,
    ));
    let resources = dictionary! { "Font" => fonts, "XObject" => dictionary! { "Form" => form } };
    let content = doc.add_object(Stream::new(
        Dictionary::new(),
        Content { operations }.encode()?,
    ));
    let pages = doc.new_object_id();
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => content, "Resources" => resources,
    });
    doc.objects.insert(
        pages,
        dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes)?;
    Ok(bytes)
}

/// Text in 10-point letters at a place.
fn at(font: &str, x: i64, y: i64, text: Object) -> Vec<Operation> {
    vec![
        op("BT", vec![]),
        op("Tf", vec![font.into(), 10.into()]),
        op("Td", vec![x.into(), y.into()]),
        op("Tj", vec![text]),
        op("ET", vec![]),
    ]
}

fn texts(pages: &[Page]) -> Vec<Vec<&str>> {
    let lines = pages.iter().flat_map(|page| &page.lines);
    lines
        .map(|line| line.cells.iter().map(|cell| cell.text.as_str()).collect())
        .collect()
}

#[test]
fn test_read_finds_cells_in_both_forms_of_widths() -> Result<()> {
    for widths in [Widths::Range, Widths::List] {
        // A jump of 5 letters' height within one text, as tables are printed.
        let row = op(
            "TJ",
            vec![vec![wide("2025"), Object::from(-5000), wide("2026")].into()],
        );
        let operations = vec![
            op("BT", vec![]),
            op("Tf", vec!["W".into(), 10.into()]),
            op("Td", vec![100.into(), 500.into()]),
            row,
            op("ET", vec![]),
        ];
        let pages = read(&pdf(operations, widths, vec![])?)?;
        assert_eq!(texts(&pages), [["2025", "2026"]]);
        let second = pages
            .first()
            .and_then(|page| page.lines.first()?.cells.get(1))
            .context("no second cell")?;
        assert!((second.left - 170.).abs() < 0.01, "{}", second.left);
        assert!((second.right - 190.).abs() < 0.01, "{}", second.right);
    }
    Ok(())
}

#[test]
fn test_read_sorts_lines_from_the_top_and_keeps_umlauts() -> Result<()> {
    let mut operations = at("S", 50, 100, Object::string_literal("low"));
    operations.extend(at("S", 50, 400, Object::string_literal(vec![b'h', 0xF6])));
    // Printed separately, but directly behind it.
    operations.extend(at("W", 60, 400, wide("he¹")));
    // Slightly higher, as cells of one row often are.
    operations.extend(at("W", 200, 401, wide("5.00 %")));
    let pages = read(&pdf(operations, Widths::Range, vec![])?)?;
    assert_eq!(texts(&pages), [vec!["höhe¹", "5.00 %"], vec!["low"]]);
    let lines = &pages.first().context("no page")?.lines;
    let distance = lines.last().context("no line")?.top - lines.first().context("no line")?.top;
    assert!((distance - 300.).abs() < 1.5, "{distance}");
    Ok(())
}

#[test]
fn test_read_follows_scales_and_forms() -> Result<()> {
    // Many printers turn the page upside down and the letters back.
    let numbers = |numbers: [i64; 6]| numbers.map(Object::from).to_vec();
    let mut operations = vec![
        op("q", vec![]),
        op("cm", numbers([2, 0, 0, -2, 0, 800])),
        op("BT", vec![]),
        op("Tf", vec!["W".into(), 10.into()]),
        op("Tm", numbers([1, 0, 0, -1, 30, 50])),
        op("Tj", vec![wide("AB")]),
        op("T*", vec![]),
        op("ET", vec![]),
        op("Q", vec![]),
    ];
    operations.push(op("Do", vec!["Form".into()]));
    let form = at("S", 10, 300, Object::string_literal("inside"));
    let pages = read(&pdf(operations, Widths::Range, form)?)?;
    assert_eq!(texts(&pages), [["AB"], ["inside"]]);
    let lines = &pages.first().context("no page")?.lines;
    let lefts: Vec<f64> = lines
        .iter()
        .flat_map(|line| &line.cells)
        .map(|cell| cell.left)
        .collect();
    assert!(
        matches!(lefts.as_slice(), [a, b] if (a - 60.).abs() < 0.01 && (b - 210.).abs() < 0.01)
    );
    Ok(())
}

#[test]
fn test_read_ignores_invisible_and_turned_text() -> Result<()> {
    let mut operations = vec![op("Tr", vec![3.into()])];
    operations.extend(at("S", 50, 400, Object::string_literal("scanned")));
    operations.push(op("Tr", vec![0.into()]));
    operations.extend([
        op("BT", vec![]),
        op("Tf", vec!["S".into(), 10.into()]),
        op("Tm", [0, 1, -1, 0, 50, 50].map(Object::from).to_vec()),
        op("Tj", vec![Object::string_literal("sideways")]),
        op("ET", vec![]),
    ]);
    let pages = read(&pdf(operations, Widths::Range, vec![])?)?;
    assert_eq!(pages, [Page { lines: Vec::new() }]);
    Ok(())
}

#[test]
fn test_read_refuses_other_files() {
    assert!(read(b"no PDF").is_err());
    assert!(read(b"").is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn test_read_gives_every_cell_back(
        rows in prop::collection::vec(prop::collection::vec("[a-zA-Z0-9%.]{1,8}", 1..4), 1..6),
    ) {
        let mut operations = Vec::new();
        for (row, y) in rows.iter().zip((100..).step_by(20)) {
            for (cell, x) in row.iter().zip((50..).step_by(100)) {
                operations.extend(at("W", x, 800 - y, wide(cell)));
            }
        }
        let bytes = pdf(operations, Widths::Range, vec![]);
        prop_assert!(bytes.is_ok());
        let pages = read(&bytes.unwrap_or_default());
        prop_assert!(pages.is_ok());
        let pages = pages.unwrap_or_default();
        prop_assert_eq!(texts(&pages), rows);
    }
}
