//! Spreadsheet templates with placeholders (FR-EXP-05, FR-EXP-11): a small workbook is built in
//! the test, filled from the report fixture and read back.

#![allow(clippy::expect_used, clippy::unwrap_used)] // Test crate; rust.md allows it in tests.

#[path = "../../dimo-report/tests/common/fixture.rs"]
mod fixture;
#[path = "common/template_builder.rs"]
mod template_builder;

use std::io::Read;

use dimo_core::{Language, Project, Timestamp};
use dimo_export::Source;
use dimo_export::template::{Feature, Problem, Template, TemplateError, catalogue};
use dimo_io::results_file::read_result_file;
use template_builder::{Options, STRINGS, build, parts, write};

fn modified() -> Timestamp {
    Timestamp::parse("2026-10-13T08:00:00Z").unwrap()
}

fn fill(template: &Template, project: &Project, language: Language) -> Vec<u8> {
    let modified = modified();
    let source = Source {
        project,
        modified: &modified,
        drawing: None,
    };
    template.fill(&source, language).unwrap().bytes
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap_or_else(|_| panic!("no part {name}"))
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn raw(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut data = Vec::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_end(&mut data)
        .unwrap();
    data
}

fn names(bytes: &[u8]) -> Vec<String> {
    let archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    archive.file_names().map(str::to_owned).collect()
}

/// The text of the first sheet as the result import reads it.
fn table(bytes: &[u8]) -> Vec<Vec<String>> {
    read_result_file(bytes).unwrap().table.rows().to_vec()
}

fn cell(rows: &[Vec<String>], reference: &str) -> String {
    let letters = reference
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .count();
    let column = reference[..letters]
        .bytes()
        .fold(0usize, |n, b| n * 26 + usize::from(b - b'A' + 1))
        - 1;
    let row: usize = reference[letters..].parse::<usize>().unwrap() - 1;
    rows.get(row)
        .and_then(|r| r.get(column))
        .cloned()
        .unwrap_or_default()
}

fn template() -> Template {
    Template::open(build(Options::default())).unwrap()
}

/// The fixture reports 8 characteristics in the numbering order 1 2 3 4 5 6 8 10.
const NUMBERS: [&str; 8] = ["1", "2", "3", "4", "5", "6", "8", "10"];

#[test]
fn the_scan_lists_placeholders_blocks_and_problems() {
    let scan = template().scan().clone();
    assert_eq!(scan.sheets, ["Check sheet", "Notes"]);
    let names: Vec<(&str, bool, u32)> = scan
        .placeholders
        .iter()
        .map(|p| (p.name.as_str(), p.known, p.count))
        .collect();
    assert_eq!(
        names,
        [
            ("part_number", true, 3),
            ("part_name", true, 1),
            ("report_date", true, 1),
            ("sample_count", true, 1),
            ("sample.1.serial", true, 1),
            ("sample.2.serial", true, 1),
            // Used in the page header too, where a row field cannot be filled.
            ("c.number", false, 2),
            ("c.requirement", true, 1),
            ("c.nominal", true, 2),
            ("c.result.1", true, 1),
            ("c.result.2", true, 1),
            ("c.result.9", true, 1),
            ("c.unit", true, 1),
            ("remarks", true, 1),
            ("nonsense", false, 1),
            ("customer", true, 2),
        ],
        "{names:?}"
    );
    assert_eq!(scan.blocks.len(), 1);
    assert_eq!(
        (
            scan.blocks[0].sheet.as_str(),
            scan.blocks[0].first_row,
            scan.blocks[0].rows
        ),
        ("Check sheet", 5, 1)
    );
    let kinds: Vec<&str> = scan
        .problems
        .iter()
        .map(|p| match p {
            Problem::UnknownPlaceholder { .. } => "unknown",
            Problem::BadPlaceholder { .. } => "bad",
            Problem::SplitPlaceholder { .. } => "split",
            Problem::Unsupported { .. } => "unsupported",
        })
        .collect();
    assert_eq!(kinds, ["bad", "unknown", "unknown"], "{:?}", scan.problems);
    assert!(!scan.blocked());
    // The name that is no characteristic name in the page header is reported as unknown.
    assert!(scan.problems.iter().any(|p| matches!(
        p,
        Problem::UnknownPlaceholder { name, at } if name == "c.number" && at.cell == "header/footer"
    )));
}

#[test]
fn rows_are_repeated_and_values_are_filled() {
    let project = fixture::project();
    let bytes = fill(&template(), &project, Language::En);
    let rows = table(&bytes);
    assert_eq!(cell(&rows, "A1"), "Part BR-2041 Bracket, left");
    assert_eq!(cell(&rows, "B2"), "2026-10-09");
    assert_eq!(cell(&rows, "D2"), "3");
    assert_eq!(cell(&rows, "D4"), "S-001");
    assert_eq!(cell(&rows, "E4"), "S-002");
    for (i, number) in NUMBERS.iter().enumerate() {
        assert_eq!(cell(&rows, &format!("A{}", 5 + i)), *number, "row {i}");
    }
    // The fixture: nominal, results of the first two parts.
    let expected = [
        ("30", "30.010", "30.000"),
        ("12.5", "12.45", "12.61"),
        ("45", "45.2", "44.5"),
        ("", "OK", "Not OK"),
        ("", "0.8", "1.6"),
        ("80", "80.12", "79.95"),
        ("20.00", "20.00", ""),
        ("-0.5", "-0.50", "-0.45"),
    ];
    for (i, (nominal, first, second)) in expected.iter().enumerate() {
        let row = 5 + i;
        assert_eq!(cell(&rows, &format!("C{row}")), *nominal, "C{row}");
        assert_eq!(cell(&rows, &format!("D{row}")), *first, "D{row}");
        assert_eq!(cell(&rows, &format!("E{row}")), *second, "E{row}");
        assert_eq!(cell(&rows, &format!("F{row}")), "", "no ninth part");
    }
    assert_eq!(cell(&rows, "K5"), "Nominal 30 mm");
    assert_eq!(cell(&rows, "K6"), "Nominal 12.5 mm");
    // The rows below moved down by seven.
    assert_eq!(cell(&rows, "A13"), "Total");
    assert_eq!(cell(&rows, "A15"), "Remarks");
    assert_eq!(
        cell(&rows, "B15"),
        "Parts deburred and cleaned.\nThread checked with a plug gauge."
    );
    assert_eq!(cell(&rows, "A16"), "{{nonsense}} and BR-2041");
    assert_eq!(cell(&rows, "A17"), "{{ broken");
    assert_eq!(cell(&rows, "A18"), "Customer: Example Machines Ltd");
    assert_eq!(cell(&rows, "A19"), "Static text");
}

#[test]
fn numbers_are_number_cells_with_the_exact_digits() {
    let bytes = fill(&template(), &fixture::project(), Language::De);
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    // Whole cell number placeholders: digits as typed, a point in the file whatever the language,
    // the style of the cell kept, no type attribute.
    assert!(
        sheet.contains("<c r=\"C11\" s=\"3\"><v>20.00</v></c>"),
        "{sheet}"
    );
    assert!(sheet.contains("<c r=\"D5\" s=\"3\"><v>30.010</v></c>"));
    assert!(sheet.contains("<c r=\"C12\" s=\"3\"><v>-0.5</v></c>"));
    assert!(sheet.contains("<c r=\"D2\" s=\"2\"><v>3</v></c>"));
    assert!(sheet.contains("<c r=\"A5\" s=\"1\"><v>1</v></c>"));
    // An attribute result is text, in the language of the export.
    assert!(sheet.contains(
        "<c r=\"D8\" s=\"3\" t=\"inlineStr\"><is><t xml:space=\"preserve\">i.O.</t></is></c>"
    ));
    // Embedded in text the German separator is used.
    assert!(sheet.contains("Nominal 12,5 mm"));
    // An empty value gives an empty cell.
    assert!(sheet.contains("<c r=\"C8\" s=\"3\"></c>"));
    // Text that is not a number stays text even for a number field.
    let rows = table(&bytes);
    assert_eq!(cell(&rows, "D2"), "3");
}

#[test]
fn rich_text_keeps_its_runs_and_headers_are_filled() {
    let bytes = fill(&template(), &fixture::project(), Language::En);
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(
        "<is><r><rPr><b/><sz val=\"11\"/></rPr><t xml:space=\"preserve\">Customer: </t></r>\
         <r><t xml:space=\"preserve\">Example Machines Ltd</t></r></is>"
    ));
    // The part number is filled in the header; a row field is not available there.
    assert!(sheet.contains("<oddHeader>&amp;LBR-2041&amp;R{{c.number}}</oddHeader>"));
    // A cell with only unknown placeholders is not touched.
    assert!(sheet.contains("<c r=\"A17\" s=\"0\" t=\"s\"><v>15</v></c>"));
}

#[test]
fn formulas_and_other_references_move_with_the_rows() {
    let bytes = fill(&template(), &fixture::project(), Language::En);
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    // A formula in the repeated row follows its copy; no stale result is kept.
    assert!(
        sheet.contains("<c r=\"G5\" s=\"3\"><f>IF(C5&gt;0,C5,0)</f></c>"),
        "{sheet}"
    );
    assert!(sheet.contains("<c r=\"G12\" s=\"3\"><f>IF(C12&gt;0,C12,0)</f></c>"));
    // A shared formula is written out in every cell.
    assert!(sheet.contains("<c r=\"H7\"><f>C7+1</f></c>"));
    assert!(
        sheet.contains("<c r=\"H13\"><f>C13+1</f><v>1</v></c>"),
        "{sheet}"
    );
    // A total over the row covers all copies.
    assert!(sheet.contains("<f>SUM(C5:C12)</f>"));
    assert!(sheet.contains("<f>SUM(G5:G12)</f>"));
    // The row attributes of the template row are repeated, the other rows move.
    assert!(sheet.contains("<row r=\"12\" ht=\"20\" customHeight=\"1\" x14ac:dyDescent=\"0.25\">"));
    assert!(sheet.contains("<row r=\"15\">"));
    assert!(
        !sheet.contains("<row r=\"6\"><c r=\"A6\""),
        "the old total row moved"
    );
    // Merged cells: the one in the rows is repeated, the one below moves.
    assert!(sheet.contains("<mergeCells count=\"9\">"));
    assert!(sheet.contains("<mergeCell ref=\"I5:J5\"/>"));
    assert!(sheet.contains("<mergeCell ref=\"I12:J12\"/>"));
    assert!(sheet.contains("<mergeCell ref=\"B15:E15\"/>"));
    // Rules and the used range.
    assert!(sheet.contains("<dimension ref=\"A1:K19\"/>"));
    assert!(sheet.contains("sqref=\"D5:E12\""));
    assert!(sheet.contains("<formula>D5&gt;0</formula>"));
    assert!(sheet.contains("sqref=\"A15\""));
    // The print area, a formula of another sheet and the picture below the rows.
    let workbook = part(&bytes, "xl/workbook.xml");
    assert!(workbook.contains("'Check sheet'!$A$1:$H$19"), "{workbook}");
    assert!(
        workbook.contains("<calcPr calcId=\"191029\" fullCalcOnLoad=\"1\"/>")
            || workbook.contains("fullCalcOnLoad=\"1\"")
    );
    let notes = part(&bytes, "xl/worksheets/sheet2.xml");
    assert!(notes.contains("<f>'Check sheet'!C13</f>"), "{notes}");
    let drawing = part(&bytes, "xl/drawings/drawing1.xml");
    assert!(drawing.contains("<xdr:row>0</xdr:row>"));
    assert!(drawing.contains("<xdr:row>14</xdr:row>"));
    assert!(drawing.contains("<xdr:row>15</xdr:row>"));
    assert!(!drawing.contains("<xdr:row>7</xdr:row>"));
    // The calculation chain names cells that moved: it is left out with its entries.
    let all = names(&bytes);
    assert!(!all.contains(&"xl/calcChain.xml".to_owned()));
    assert!(!part(&bytes, "[Content_Types].xml").contains("calcChain"));
    assert!(!part(&bytes, "xl/_rels/workbook.xml.rels").contains("calcChain"));
}

#[test]
fn parts_without_a_change_are_copied_as_they_are() {
    let original = build(Options::default());
    let bytes = fill(
        &Template::open(original.clone()).unwrap(),
        &fixture::project(),
        Language::En,
    );
    for name in [
        "docProps/app.xml",
        "xl/styles.xml",
        "xl/sharedStrings.xml",
        "xl/media/image1.png",
        "_rels/.rels",
        "xl/worksheets/_rels/sheet1.xml.rels",
    ] {
        assert_eq!(raw(&original, name), raw(&bytes, name), "{name}");
    }
    // The entries are in the order of the template; the fixed time is set on every one.
    let before: Vec<String> = names(&original)
        .into_iter()
        .filter(|n| n != "xl/calcChain.xml")
        .collect();
    assert_eq!(names(&bytes), before);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).unwrap();
    for i in 0..archive.len() {
        let file = archive.by_index(i).unwrap();
        assert_eq!(
            file.last_modified(),
            Some(zip::DateTime::default()),
            "{}",
            file.name()
        );
    }
    // Text outside the changed cells is kept byte for byte.
    let sheet = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.starts_with(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns="
    ));
    assert!(
        sheet.contains("<cols><col min=\"1\" max=\"1\" width=\"12\" customWidth=\"1\"/></cols>")
    );
    assert!(sheet.contains("<pageMargins left=\"0.7\""));
}

#[test]
fn a_sheet_without_placeholders_is_not_touched_when_nothing_moves() {
    // A project without characteristics keeps the row once: nothing moves, so only the sheets
    // with placeholders are rewritten.
    let mut project = fixture::project();
    project.characteristics.clear();
    project.results.clear();
    let original = build(Options::default());
    let bytes = fill(
        &Template::open(original.clone()).unwrap(),
        &project,
        Language::En,
    );
    let rows = table(&bytes);
    assert_eq!(cell(&rows, "A5"), "", "the row stays, empty");
    assert_eq!(cell(&rows, "A6"), "Total");
    assert_eq!(cell(&rows, "A8"), "Remarks");
    assert!(part(&bytes, "xl/worksheets/sheet2.xml").contains("Example Machines Ltd"));
    assert_eq!(
        raw(&original, "xl/drawings/drawing1.xml"),
        raw(&bytes, "xl/drawings/drawing1.xml")
    );
    // Nothing moved: the calculation chain stays.
    assert!(names(&bytes).contains(&"xl/calcChain.xml".to_owned()));
}

#[test]
fn a_project_without_parts_leaves_result_cells_empty() {
    let project = fixture::without_samples();
    let bytes = fill(&template(), &project, Language::En);
    let rows = table(&bytes);
    assert_eq!(cell(&rows, "A5"), "1");
    assert_eq!(cell(&rows, "D5"), "");
    assert_eq!(cell(&rows, "D4"), "");
    assert_eq!(cell(&rows, "D2"), "0");
}

#[test]
fn the_same_template_and_project_give_the_same_bytes() {
    let first = fill(&template(), &fixture::project(), Language::En);
    let second = fill(&template(), &fixture::project(), Language::En);
    assert_eq!(first, second);
    let opened = template();
    assert_eq!(
        fill(&opened, &fixture::project(), Language::De),
        fill(&opened, &fixture::project(), Language::De)
    );
    assert_ne!(first, fill(&opened, &fixture::project(), Language::De));
}

#[test]
fn what_cannot_move_is_refused_by_name() {
    let with_table = Template::open(build(Options {
        table: true,
        ..Options::default()
    }))
    .unwrap();
    assert!(with_table.scan().blocked());
    assert!(with_table.scan().problems.contains(&Problem::Unsupported {
        sheet: "Check sheet".to_owned(),
        feature: Feature::Table,
    }));
    let modified = modified();
    let project = fixture::project();
    let source = Source {
        project: &project,
        modified: &modified,
        drawing: None,
    };
    let refused = with_table.fill(&source, Language::En);
    assert!(matches!(
        refused,
        Err(TemplateError::Refused(ref problems)) if problems.len() == 1
    ));
    let chart = Template::open(build(Options {
        chart: true,
        ..Options::default()
    }))
    .unwrap();
    assert!(chart.scan().problems.contains(&Problem::Unsupported {
        sheet: "Check sheet".to_owned(),
        feature: Feature::Chart,
    }));
}

#[test]
fn files_that_are_no_template_are_refused() {
    let open = |bytes: Vec<u8>| Template::open(bytes).unwrap_err();
    // An old binary spreadsheet or a file with a password.
    let mut xls = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    xls.extend([0u8; 600]);
    assert_eq!(open(xls), TemplateError::Unsupported);
    assert_eq!(open(b"a;b\n1;2\n".to_vec()), TemplateError::NotSpreadsheet);
    assert_eq!(open(Vec::new()), TemplateError::NotSpreadsheet);
    // A ZIP file that is no workbook.
    let zip = write(&[("hello.txt".to_owned(), b"hello".to_vec())]);
    assert_eq!(open(zip), TemplateError::NotSpreadsheet);
    // Damaged.
    let mut damaged = build(Options::default());
    damaged.truncate(damaged.len() / 2);
    assert!(matches!(open(damaged), TemplateError::Damaged(_)));
    let mut junk = b"PK\x03\x04".to_vec();
    junk.extend([7u8; 200]);
    assert!(matches!(open(junk), TemplateError::Damaged(_)));
    // A macro workbook would be written as .xlsx with the wrong content type.
    assert_eq!(
        open(build(Options {
            macros: true,
            ..Options::default()
        })),
        TemplateError::Unsupported
    );
    // Too large.
    let big = vec![0u8; usize::try_from(dimo_export::template::MAX_TEMPLATE_BYTES).unwrap() + 1];
    assert_eq!(open(big), TemplateError::TooLarge);
    // A sheet that refers to a missing part.
    let mut broken = parts(Options::default());
    broken.retain(|(name, _)| name != "xl/worksheets/sheet2.xml");
    assert!(matches!(open(write(&broken)), TemplateError::Damaged(_)));
    // A document type declaration is not read.
    let mut dtd = parts(Options::default());
    for (name, data) in &mut dtd {
        if name == "xl/worksheets/sheet2.xml" {
            let text = String::from_utf8(data.clone()).unwrap();
            *data = text
                .replacen("?>\n", "?>\n<!DOCTYPE x [<!ENTITY a \"b\">]>", 1)
                .into_bytes();
        }
    }
    assert!(matches!(open(write(&dtd)), TemplateError::Damaged(_)));
}

#[test]
fn every_name_of_the_list_is_in_the_user_guides() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/user");
    for language in ["en", "de"] {
        let dir = root.join(language);
        let mut guide = String::new();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "md") {
                guide.push_str(&std::fs::read_to_string(path).unwrap());
            }
        }
        for field in catalogue() {
            assert!(
                guide.contains(&format!("`{{{{{}}}}}`", field.name)),
                "{language}: placeholder {} is not in the user guide",
                field.name
            );
        }
    }
}

#[test]
fn the_template_strings_are_what_the_builder_documents() {
    // The expected cells above rely on the order of the strings.
    assert_eq!(STRINGS[7], "{{c.number}}");
    assert_eq!(STRINGS[21], "Nominal {{c.nominal}} {{c.unit}}");
}

/// A template written by a workbook library instead of by the test builder: its parts and
/// attributes are those of a real writer, so the fill is not only right for the builder's XML.
#[test]
fn a_workbook_from_a_writer_library_is_filled() {
    use rust_xlsxwriter::{Format, Workbook};

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Check").unwrap();
    let bold = Format::new().set_bold();
    let number = Format::new().set_num_format("0.000");
    sheet
        .merge_range(0, 0, 0, 3, "Part {{part_number}} {{part_name}}", &bold)
        .unwrap();
    sheet.write_string(2, 0, "No.").unwrap();
    sheet.write_string(2, 1, "Nominal").unwrap();
    sheet.write_string(2, 2, "Result").unwrap();
    sheet.write_string(3, 0, "{{c.number}}").unwrap();
    sheet
        .write_string_with_format(3, 1, "{{c.nominal}}", &number)
        .unwrap();
    sheet
        .write_string_with_format(3, 2, "{{c.result.1}}", &number)
        .unwrap();
    sheet.write_formula(3, 3, "=IF(C4>0,1,0)").unwrap();
    sheet.write_string(4, 0, "Total").unwrap();
    sheet.write_formula(4, 3, "=SUM(D4:D4)").unwrap();
    let template = Template::open(workbook.save_to_buffer().unwrap()).unwrap();
    assert!(!template.scan().blocked());
    assert_eq!(template.scan().blocks.len(), 1);

    let bytes = fill(&template, &fixture::project(), Language::En);
    let rows = table(&bytes);
    assert_eq!(cell(&rows, "A1"), "Part BR-2041 Bracket, left");
    for (i, number) in NUMBERS.iter().enumerate() {
        assert_eq!(cell(&rows, &format!("A{}", 4 + i)), *number, "row {i}");
    }
    assert_eq!(cell(&rows, "B4"), "30");
    assert_eq!(cell(&rows, "C4"), "30.010");
    assert_eq!(cell(&rows, "A12"), "Total");
    let xml = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("<f>SUM(D4:D11)</f>"), "{xml}");
    assert!(xml.contains("<f>IF(C11&gt;0,1,0)</f>"), "{xml}");
    assert!(xml.contains("<mergeCell ref=\"A1:D1\"/>"), "{xml}");
    // A number is a number cell and keeps the style of its template cell.
    assert!(xml.contains("<v>30.010</v>"), "{xml}");
    // The result opens again as a template with nothing left to fill.
    let again = Template::open(bytes).unwrap();
    assert_eq!(again.scan().placeholders, []);
}
