//! Result files read into cells (FR-MEA-04, A.4): delimiters, encodings, quotes and the first
//! sheet of a workbook, plus the example files of the user guide through the whole plan.

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.

use std::io::{Cursor, Write};

use dimo_io::results_file::{
    FileKind, MAX_FILE_BYTES, ResultFileError, TextEncoding, read_result_file,
};
use rust_xlsxwriter::Workbook;
use zip::write::SimpleFileOptions;

fn rows(file: &dimo_io::results_file::ResultFile) -> Vec<Vec<&str>> {
    file.table
        .rows()
        .iter()
        .map(|r| r.iter().map(String::as_str).collect())
        .collect()
}

fn text(bytes: &[u8]) -> (Vec<Vec<String>>, char, TextEncoding) {
    let file = read_result_file(bytes).unwrap();
    let FileKind::Text {
        delimiter,
        encoding,
    } = file.kind
    else {
        panic!("not text");
    };
    (file.table.rows().to_vec(), delimiter, encoding)
}

fn strings(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|r| r.iter().map(|c| (*c).to_owned()).collect())
        .collect()
}

#[test]
fn delimiters_are_found_from_the_first_lines() {
    let cases: [(&str, &str, char, &[&[&str]]); 8] = [
        (
            "comma",
            "No,A,B\n1,10.5,10.6\n2,7,7.1\n",
            ',',
            &[
                &["No", "A", "B"],
                &["1", "10.5", "10.6"],
                &["2", "7", "7.1"],
            ],
        ),
        (
            "semicolon with decimal commas",
            "No;A;B\n1;10,5;10,6\n2;7;7,1\n",
            ';',
            &[
                &["No", "A", "B"],
                &["1", "10,5", "10,6"],
                &["2", "7", "7,1"],
            ],
        ),
        (
            "tab",
            "No\tA\n1\t10,5\n2\t7,25\n",
            '\t',
            &[&["No", "A"], &["1", "10,5"], &["2", "7,25"]],
        ),
        (
            "two columns, decimal commas, semicolon wins",
            "No;Value\n1;1,5\n2;2,5\n",
            ';',
            &[&["No", "Value"], &["1", "1,5"], &["2", "2,5"]],
        ),
        (
            "quoted delimiters and line breaks",
            "No,Note\n1,\"a,b\"\n2,\"line\nbreak\"\n",
            ',',
            &[&["No", "Note"], &["1", "a,b"], &["2", "line\nbreak"]],
        ),
        (
            "ragged rows and CRLF",
            "a;b;c\r\n1;2\r\n3;4;5;6\r\n",
            ';',
            &[&["a", "b", "c"], &["1", "2"], &["3", "4", "5", "6"]],
        ),
        ("single column", "7\n8\n", ',', &[&["7"], &["8"]]),
        ("empty", "", ',', &[]),
    ];
    for (what, input, delimiter, want) in cases {
        let (got, found, encoding) = text(input.as_bytes());
        assert_eq!(got, strings(want), "{what}");
        assert_eq!(found, delimiter, "{what}");
        assert_eq!(encoding, TextEncoding::Utf8, "{what}");
    }
}

#[test]
fn encodings_are_recognized() {
    // UTF-8 with a byte order mark: the mark is not part of the first cell.
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice("Nr;1\nä;2\n".as_bytes());
    let (got, _, encoding) = text(&bom);
    assert_eq!(got[0][0], "Nr");
    assert_eq!(got[1][0], "ä");
    assert_eq!(encoding, TextEncoding::Utf8);

    // UTF-16 little and big endian, as the "Unicode text" of a spreadsheet program.
    let units: Vec<u16> = "Nr\tPrüfer\n1\tMüller\n".encode_utf16().collect();
    let mut le = vec![0xFF, 0xFE];
    le.extend(units.iter().flat_map(|u| u.to_le_bytes()));
    let mut be = vec![0xFE, 0xFF];
    be.extend(units.iter().flat_map(|u| u.to_be_bytes()));
    for bytes in [le, be] {
        let (got, delimiter, encoding) = text(&bytes);
        assert_eq!(got, strings(&[&["Nr", "Prüfer"], &["1", "Müller"]]));
        assert_eq!((delimiter, encoding), ('\t', TextEncoding::Utf16));
    }

    // Windows-1252: the "CSV" of a German spreadsheet program.
    let ansi = b"Nr;Pr\xfcfer;Preis\n1;M\xfcller;5\x80\n";
    let (got, _, encoding) = text(ansi);
    assert_eq!(got[0][1], "Prüfer");
    assert_eq!(got[1][2], "5€");
    assert_eq!(encoding, TextEncoding::Windows1252);
}

#[test]
fn files_that_are_not_readable_are_refused() {
    assert_eq!(
        read_result_file(b"abc\0def").unwrap_err(),
        ResultFileError::NotText
    );
    assert_eq!(
        read_result_file(&[0xD0, 0xCF, 0x11, 0xE0, 0, 0]).unwrap_err(),
        ResultFileError::Unsupported
    );
    let big = vec![b'a'; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    assert_eq!(
        read_result_file(&big).unwrap_err(),
        ResultFileError::TooLarge
    );
    // Starts like a zip, is not one.
    assert!(matches!(
        read_result_file(b"PK\x03\x04 nothing").unwrap_err(),
        ResultFileError::Damaged(_)
    ));
    let many = "1\n".repeat(dimo_core::result_import::MAX_ROWS + 1);
    assert_eq!(
        read_result_file(many.as_bytes()).unwrap_err(),
        ResultFileError::TooManyRows
    );
}

#[test]
fn the_first_sheet_of_a_workbook_is_read() {
    let mut book = Workbook::new();
    let first = book.add_worksheet();
    first.write_string(0, 0, "No").unwrap();
    first.write_string(0, 1, "SN-1").unwrap();
    first.write_string(0, 3, "SN-3").unwrap();
    first.write_number(1, 0, 1).unwrap();
    first.write_number(1, 1, 12.1).unwrap();
    first.write_number(1, 3, -0.02).unwrap();
    first.write_string(3, 0, "24").unwrap();
    first.write_string(3, 1, "ok").unwrap();
    first.write_boolean(4, 0, true).unwrap();
    let second = book.add_worksheet();
    second.write_string(0, 0, "other sheet").unwrap();
    let bytes = book.save_to_buffer().unwrap();

    let file = read_result_file(&bytes).unwrap();
    assert_eq!(file.kind, FileKind::Spreadsheet);
    assert_eq!(
        rows(&file),
        vec![
            vec!["No", "SN-1", "", "SN-3"],
            vec!["1", "12.1", "", "-0.02"],
            vec![],
            vec!["24", "ok"],
            vec!["TRUE"],
        ]
    );
}

/// A workbook written by hand: inline strings, rich text with a phonetic hint, a first sheet
/// that is not `sheet1.xml`, and rows and cells without references.
fn workbook(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in parts {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const BOOK: &str = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
 xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
 <sheets><sheet name="Results" sheetId="3" r:id="rId9"/><sheet name="Old" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
 <Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
 <Relationship Id="rId9" Target="worksheets/sheet2.xml"/></Relationships>"#;

#[test]
fn a_hand_written_workbook_is_read_by_its_relations() {
    let strings = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
 <si><t>Merkmal-Nr.</t></si>
 <si><r><t>SN-</t></r><r><rPr/><t xml:space="preserve">7</t></r><rPh><t>ignored</t></rPh></si></sst>"#;
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
 <row r="2"><c r="A2" t="s"><v>0</v></c><c r="C2" t="s"><v>1</v></c><c t="inlineStr"><is><t>after C</t></is></c></row>
 <row><c r="A3"><v>1</v></c><c r="B3" t="str"><v>7,5</v></c><c r="C3" t="e"><v>#DIV/0!</v></c></row>
 <row r="5"><c><v>x</v></c><c><f>1+1</f><v>2</v></c></row>
 </sheetData></worksheet>"#;
    let old = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
 <row r="1"><c r="A1" t="inlineStr"><is><t>wrong sheet</t></is></c></row></sheetData></worksheet>"#;
    let bytes = workbook(&[
        ("xl/workbook.xml", BOOK),
        ("xl/_rels/workbook.xml.rels", RELS),
        ("xl/sharedStrings.xml", strings),
        ("xl/worksheets/sheet1.xml", old),
        ("xl/worksheets/sheet2.xml", sheet),
    ]);
    let file = read_result_file(&bytes).unwrap();
    assert_eq!(
        rows(&file),
        vec![
            vec![],
            vec!["Merkmal-Nr.", "", "SN-7", "after C"],
            vec!["1", "7,5"],
            vec![],
            vec!["x", "2"],
        ]
    );
}

#[test]
fn damaged_and_hostile_workbooks_are_refused() {
    let sheet_only = |body: &str| workbook(&[("xl/worksheets/sheet1.xml", body)]);
    let cases = [
        ("no sheet", workbook(&[("xl/other.xml", "<a/>")])),
        ("not xml", sheet_only("<worksheet><sheetData>")),
        (
            "doctype",
            sheet_only(
                r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><worksheet><sheetData><row r="1"><c r="A1"><v>&a;</v></c></row></sheetData></worksheet>"#,
            ),
        ),
    ];
    for (what, bytes) in cases {
        assert!(
            matches!(
                read_result_file(&bytes).unwrap_err(),
                ResultFileError::Damaged(_)
            ),
            "{what}"
        );
    }
    let far = sheet_only(
        r#"<worksheet><sheetData><row r="999999"><c r="A999999"><v>1</v></c></row></sheetData></worksheet>"#,
    );
    assert_eq!(
        read_result_file(&far).unwrap_err(),
        ResultFileError::TooManyRows
    );
    // A cell beyond the widest column is left out, not stored.
    let wide = sheet_only(
        r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="ZZZ1"><v>2</v></c></row></sheetData></worksheet>"#,
    );
    assert_eq!(rows(&read_result_file(&wide).unwrap()), vec![vec!["1"]]);
}

/// The example files of the user guide (`scripts/fixtures/results`) read, get a suggested
/// mapping and import without trouble into a project with matching characteristics.
#[test]
fn the_guide_examples_are_suggested_and_planned() {
    use dimo_core::characteristic::FieldValue;
    use dimo_core::decimal::parse_decimal;
    use dimo_core::{
        ConflictPolicy, DecimalSign, Document, ImportLayout, plan_import, suggest_mapping,
    };

    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/fixtures/results");
    let by_part = read_result_file(&std::fs::read(dir.join("by-part-de.csv")).unwrap()).unwrap();
    let by_row = read_result_file(&std::fs::read(dir.join("by-row-en.csv")).unwrap()).unwrap();
    assert!(matches!(
        by_part.kind,
        FileKind::Text {
            delimiter: ';',
            encoding: TextEncoding::Utf8
        }
    ));
    assert!(matches!(by_row.kind, FileKind::Text { delimiter: ',', .. }));

    let m_part = suggest_mapping(&by_part.table);
    assert_eq!(m_part.layout, ImportLayout::CharacteristicRows);
    assert_eq!(m_part.first_value_column, 3);
    assert_eq!(m_part.decimal, DecimalSign::Comma);
    let m_row = suggest_mapping(&by_row.table);
    assert_eq!(m_row.layout, ImportLayout::MeasurementRows);
    assert_eq!(
        (
            m_row.serial_column,
            m_row.characteristic_column,
            m_row.value_column
        ),
        (0, 1, 2)
    );

    // Three dimensions with limits and a fourth without, numbered 1 to 4 (the files name 24
    // and 99 as well: unmatched rows).
    let mut env = dimo_core::FixedEnvironment::new();
    let mut doc = Document::new(minimal_project(&mut env));
    for nominal in ["7.9", "7.98", "30", ""] {
        let values = if nominal.is_empty() {
            vec![]
        } else {
            vec![
                FieldValue::Nominal(parse_decimal(nominal).unwrap().into()),
                FieldValue::UpperDev(parse_decimal("0.1").unwrap().into()),
                FieldValue::LowerDev(parse_decimal("-0.1").unwrap().into()),
            ]
        };
        let n = doc.project().characteristics.len();
        let sheet = doc.project().revisions[0].sheets[0].id;
        doc.execute(
            dimo_core::Command::AddCharacteristic {
                sheet,
                position: dimo_core::Point {
                    x: 40.0 + 40.0 * f64::from(u32::try_from(n).unwrap()),
                    y: 40.0,
                },
                anchor: dimo_core::Point { x: 10.0, y: 40.0 },
                region: None,
                values,
                insert_after: None,
            },
            &mut env,
        )
        .unwrap();
    }
    let a = plan_import(doc.project(), &by_part.table, &m_part, ConflictPolicy::Skip);
    assert_eq!(a.preview.problem, None);
    assert_eq!(a.preview.new_parts, ["1", "3", "4"]);
    assert_eq!(a.preview.results, 9);
    assert_eq!(a.preview.unmatched_rows, 2);
    assert_eq!(a.preview.invalid_values, 0);
    let b = plan_import(doc.project(), &by_row.table, &m_row, ConflictPolicy::Skip);
    assert_eq!(b.preview.problem, None);
    assert_eq!(b.preview.new_parts, ["5", "6"]);
    assert_eq!((b.preview.results, b.preview.unmatched_rows), (5, 2));
}

fn minimal_project(env: &mut dimo_core::FixedEnvironment) -> dimo_core::Project {
    use dimo_core::{
        DrawingRevision, DrawingSource, Environment, ProjectInfo, RevisionId, Sha256Hex, Sheet,
        SheetId, SheetKind, Size, Timestamp,
    };
    let sheet = Sheet::new(
        SheetId::from_uuid(env.new_uuid()),
        0,
        Size {
            width: 595.0,
            height: 842.0,
        },
        SheetKind::VectorText,
    );
    dimo_core::Project::new(
        ProjectInfo::default(),
        DrawingRevision {
            id: RevisionId::from_uuid(env.new_uuid()),
            label: "A".into(),
            file_name: "part.pdf".into(),
            sha256: Sha256Hex::from_bytes(&[1; 32]),
            source: DrawingSource::Pdf,
            imported_at: Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
            sheets: vec![sheet],
        },
    )
}
