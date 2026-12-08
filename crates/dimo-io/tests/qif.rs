//! QIF plans and results (FR-EXP-10, FR-EXP-11, FR-MEA-05, A.26): the exported document of the
//! report fixture as a snapshot, determinism, a round trip through the import plan, matching,
//! and the refusals of the reader.

#![allow(clippy::unwrap_used, clippy::expect_used)] // Test crate; rust.md allows it in tests.

#[path = "../../dimo-report/tests/common/fixture.rs"]
mod fixture;

use std::collections::BTreeSet;

use dimo_core::{
    ConflictPolicy, ImportIssueReason, Project, ResultTable, ResultValue, plan_import,
};
use dimo_io::export::{ExportOptions, Exporter};
use dimo_io::qif::{self, QifError, QifExporter, QifTargets};
use dimo_io::results_file::{
    FileKind, MAX_FILE_BYTES, ResultFileError, read_result_file, read_result_file_for,
};

fn read(text: &str, project: &Project) -> Result<ResultTable, QifError> {
    qif::read_results(text, &QifTargets::of(project))
}

/// The project as a user would have it before the import: same characteristics, no parts.
fn without_results(project: &Project) -> Project {
    let mut empty = project.clone();
    empty.results.clear();
    empty.samples.clear();
    empty
}

#[test]
fn the_plan_snapshot() {
    insta::assert_snapshot!(qif::document(&fixture::project(), false));
}

#[test]
fn the_results_snapshot() {
    insta::assert_snapshot!(qif::document(&fixture::project(), true));
}

/// FR-EXP-11: the same project gives the same bytes, through the exporter as well.
#[test]
fn equal_projects_give_equal_bytes() {
    for results in [false, true] {
        let first = qif::document(&fixture::project(), results);
        assert_eq!(first, qif::document(&fixture::project(), results));
        let mut bytes = Vec::new();
        QifExporter { results }
            .export(&fixture::project(), &ExportOptions::default(), &mut bytes)
            .unwrap();
        assert_eq!(bytes, first.as_bytes());
    }
    assert_ne!(
        qif::document(&fixture::project(), false),
        qif::document(&fixture::project(), true)
    );
    assert!(!qif::document(&fixture::project(), true).contains('\r'));
}

/// The document is well formed XML with unique ids, and what the plan lists is what is
/// inspected: the rejected note and the reference dimension are left out.
#[test]
fn the_document_is_well_formed_and_lists_the_inspected_characteristics() {
    let text = qif::document(&fixture::project(), true);
    let doc = roxmltree::Document::parse(&text).unwrap();
    let root = doc.root_element();
    assert_eq!(root.tag_name().name(), "QIFDocument");
    assert_eq!(root.attribute("versionQIF"), Some("3.0.0"));
    let mut ids = BTreeSet::new();
    for node in doc.descendants().filter(roxmltree::Node::is_element) {
        if let Some(id) = node.attribute("id") {
            assert!(ids.insert(id.to_owned()), "id {id} twice");
        }
    }
    let items: Vec<&str> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name().ends_with("CharacteristicItem"))
        .map(|n| n.tag_name().name())
        .collect();
    // 10 characteristics, minus the rejected note and the reference dimension.
    assert_eq!(items.len(), 8);
    assert!(items.contains(&"DiameterCharacteristicItem"));
    assert!(items.contains(&"AngleOfIntersectionCharacteristicItem"));
    assert!(items.contains(&"AttributeCharacteristicItem"));
    // Exact digits: the scale of a stored limit is kept.
    assert!(text.contains("<MaxValue>30.021</MaxValue>"));
    assert!(text.contains("<MinValue>30.000</MinValue>"));
    // A plan holds no results.
    assert!(!qif::document(&fixture::project(), false).contains("MeasurementResults"));
}

#[test]
fn text_is_escaped_and_invalid_characters_are_left_out() {
    let mut project = fixture::project();
    project.characteristics[0].requirement_text = "a<b & \"c\"\u{1}\nz".into();
    project.info.part_name = "Part <1>".into();
    let text = qif::document(&project, false);
    let doc = roxmltree::Document::parse(&text).unwrap();
    let value = doc
        .descendants()
        .filter(|n| n.has_tag_name("Value"))
        .filter_map(|n| n.text())
        .find(|t| t.starts_with("a<b"))
        .unwrap();
    assert_eq!(value, "a<b & \"c\"\nz");
    assert!(
        doc.descendants()
            .any(|n| n.has_tag_name("Name") && n.text() == Some("Part <1>"))
    );
}

/// The results of the plan come back through the import plan into the right cells.
#[test]
fn a_round_trip_lands_every_result_in_its_cell() {
    let original = fixture::project();
    let text = qif::document(&original, true);
    let target = without_results(&original);
    let table = read(&text, &target).unwrap();
    let plan = plan_import(
        &target,
        &table,
        &qif::import_mapping(),
        ConflictPolicy::Skip,
    );
    assert_eq!(plan.preview.problem, None);
    assert_eq!(plan.preview.issues_total, 0, "{:?}", plan.preview.issues);
    assert_eq!(plan.preview.new_parts, ["S-001", "S-002", "S-003"]);

    let mut expected: Vec<(String, dimo_core::CharId, String)> = Vec::new();
    for result in &original.results {
        let serial = original.sample(result.sample).unwrap().serial.clone();
        let text = match result.value {
            ResultValue::Variable { value } => value.to_string(),
            ResultValue::Attribute { value } => match value {
                dimo_core::AttributeValue::Ok => "ok".to_owned(),
                dimo_core::AttributeValue::NotOk => "not ok".to_owned(),
            },
        };
        expected.push((serial, result.characteristic, text));
    }
    let mut got: Vec<(String, dimo_core::CharId, String)> = plan
        .results
        .iter()
        .map(|r| {
            let dimo_core::ImportSample::New { index } = r.sample else {
                panic!("a new part");
            };
            (
                plan.samples[usize::try_from(index).unwrap()].serial.clone(),
                r.characteristic,
                r.text.clone(),
            )
        })
        .collect();
    expected.sort();
    got.sort();
    // The one characteristic in inches comes back through millimetres: same number, and the
    // digits the division gives.
    let inch = original
        .characteristics
        .iter()
        .find(|c| c.unit == Some(dimo_core::Unit::In))
        .unwrap()
        .id;
    let (expected_inch, expected_rest): (Vec<_>, Vec<_>) =
        expected.into_iter().partition(|(_, id, _)| *id == inch);
    let (got_inch, got_rest): (Vec<_>, Vec<_>) =
        got.into_iter().partition(|(_, id, _)| *id == inch);
    assert_eq!(got_rest, expected_rest);
    assert_eq!(got_inch.len(), expected_inch.len());
    for (g, e) in got_inch.iter().zip(&expected_inch) {
        let (g, e): (rust_decimal::Decimal, rust_decimal::Decimal) =
            (g.2.parse().unwrap(), e.2.parse().unwrap());
        assert_eq!(g, e);
    }
    assert_eq!(plan.results.len(), original.results.len());
}

/// A results document built by hand: matched by the item name when it carries no id of this
/// app, the status of an attribute characteristic, conflicts with existing results, and rows
/// the plan leaves out.
#[test]
fn matching_falls_back_to_the_item_name() {
    let project = fixture::project();
    // Items without the id attribute, as another system writes them.
    let document = |serial: &str, body: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<QIFDocument xmlns="http://qifstandards.org/xsd/qif3" versionQIF="3.0.0">
  <Characteristics>
    <CharacteristicItems n="4">
      <LinearCharacteristicItem id="11"><Name>2</Name></LinearCharacteristicItem>
      <DiameterCharacteristicItem id="12"><Name>1</Name></DiameterCharacteristicItem>
      <AttributeCharacteristicItem id="13"><Name>4</Name></AttributeCharacteristicItem>
      <LinearCharacteristicItem id="14"><Name>99</Name></LinearCharacteristicItem>
    </CharacteristicItems>
  </Characteristics>
  <MeasurementResultsSet n="1">
    <MeasurementResults id="1">
      <InspectionTraceability><SerialNumber>{serial}</SerialNumber></InspectionTraceability>
      <MeasuredCharacteristics>
        <CharacteristicMeasurements>{body}</CharacteristicMeasurements>
      </MeasuredCharacteristics>
    </MeasurementResults>
  </MeasurementResultsSet>
</QIFDocument>"#
        )
    };
    let body = r#"
      <LinearCharacteristicMeasurement id="21"><CharacteristicItemId>11</CharacteristicItemId><Value>12.50</Value></LinearCharacteristicMeasurement>
      <DiameterCharacteristicMeasurement id="22"><CharacteristicItemId>12</CharacteristicItemId><Value>3.0005E1</Value></DiameterCharacteristicMeasurement>
      <AttributeCharacteristicMeasurement id="23"><CharacteristicItemId>13</CharacteristicItemId><Status><CharacteristicStatusEnum>FAIL</CharacteristicStatusEnum></Status></AttributeCharacteristicMeasurement>
      <LinearCharacteristicMeasurement id="24"><CharacteristicItemId>14</CharacteristicItemId><Value>1</Value></LinearCharacteristicMeasurement>
      <LinearCharacteristicMeasurement id="25"><CharacteristicItemId>11</CharacteristicItemId><Status><CharacteristicStatusEnum>UNKNOWN</CharacteristicStatusEnum></Status></LinearCharacteristicMeasurement>"#;
    let table = read(&document("S-001", body), &project).unwrap();
    // The header and the four measurements with a value: the last one has none.
    assert_eq!(table.row_count(), 5);
    let plan = plan_import(
        &project,
        &table,
        &qif::import_mapping(),
        ConflictPolicy::Skip,
    );
    assert_eq!(plan.preview.problem, None);
    // S-001 exists: 12.50 differs from the stored 12.45 (a conflict, kept), the diameter value
    // differs from 30.010, the attribute differs from ok. Item 99 is unknown.
    assert_eq!(plan.preview.conflicts, 3);
    assert_eq!(plan.preview.results, 0);
    assert_eq!(plan.preview.unmatched_rows, 1);
    assert_eq!(
        plan.preview.issues[0].reason,
        ImportIssueReason::UnknownCharacteristic
    );
    let replace = plan_import(
        &project,
        &table,
        &qif::import_mapping(),
        ConflictPolicy::Replace,
    );
    assert_eq!(replace.preview.results, 3);
    let texts: Vec<&str> = replace.results.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, ["12.50", "30.005", "not ok"]);
    assert!(replace.results.iter().all(|r| r.row >= 2));

    // A new serial: nothing to conflict with, three parts' worth of cells in one new part.
    let fresh = read(&document("NEW-1", body), &project).unwrap();
    let plan = plan_import(
        &project,
        &fresh,
        &qif::import_mapping(),
        ConflictPolicy::Skip,
    );
    assert_eq!(plan.preview.new_parts, ["NEW-1"]);
    assert_eq!(plan.preview.results, 3);
    assert_eq!(plan.preview.conflicts, 0);
}

/// The id of this app wins over the name: an item whose name is another characteristic's
/// number still goes to the characteristic its id names.
#[test]
fn the_written_id_wins_over_the_name() {
    let project = fixture::project();
    let text = qif::document(&project, true);
    // Rename every item to a number that is not in the project.
    let renamed = text.replace("<Name>2</Name>", "<Name>77</Name>");
    let table = read(&renamed, &without_results(&project)).unwrap();
    assert!(table.rows().iter().skip(1).all(|row| row[0] != "77"));
    assert!(table.rows().iter().skip(1).any(|row| row[0] == "2"));
}

#[test]
fn inches_and_millimetres_are_converted() {
    let project = fixture::project();
    let inch = project
        .characteristics
        .iter()
        .find(|c| c.unit == Some(dimo_core::Unit::In))
        .unwrap();
    // The plan states the inch characteristic in millimetres: -0.5 in is -12.7 mm.
    let text = qif::document(&project, false);
    assert!(text.contains("<TargetValue>-12.70</TargetValue>"), "{text}");

    let document = |unit: &str, value: &str| {
        format!(
            r#"<QIFDocument xmlns="http://qifstandards.org/xsd/qif3">
  <FileUnits><PrimaryUnits>{unit}</PrimaryUnits></FileUnits>
  <Characteristics><CharacteristicItems>
    <LinearCharacteristicItem id="1"><Name>{}</Name></LinearCharacteristicItem>
    <LinearCharacteristicItem id="2"><Name>2</Name></LinearCharacteristicItem>
  </CharacteristicItems></Characteristics>
  <MeasurementResultsSet><MeasurementResults>
    <InspectionTraceability><SerialNumber>A</SerialNumber></InspectionTraceability>
    <LinearCharacteristicMeasurement><CharacteristicItemId>1</CharacteristicItemId><Value>{value}</Value></LinearCharacteristicMeasurement>
    <LinearCharacteristicMeasurement><CharacteristicItemId>2</CharacteristicItemId><Value>{value}</Value></LinearCharacteristicMeasurement>
  </MeasurementResults></MeasurementResultsSet>
</QIFDocument>"#,
            inch.number
        )
    };
    let mm = "<LinearUnit><SIUnitName>meter</SIUnitName><UnitConversion><Factor>0.001</Factor></UnitConversion></LinearUnit>";
    let table = read(&document(mm, "25.4"), &project).unwrap();
    assert_eq!(
        table.cell(1, 2),
        "1",
        "25.4 mm is 1 in for the inch characteristic"
    );
    assert_eq!(
        table.cell(2, 2),
        "25.4",
        "no conversion for a millimetre one"
    );
    let inches = "<LinearUnit><UnitName>inch</UnitName></LinearUnit>";
    let table = read(&document(inches, "1.5"), &project).unwrap();
    assert_eq!(table.cell(1, 2), "1.5");
    assert_eq!(
        table.cell(2, 2),
        "38.10",
        "an exact conversion to millimetres"
    );
}

#[test]
fn a_plan_has_no_results_and_other_files_are_refused() {
    let project = fixture::project();
    let plan = qif::document(&project, false);
    assert_eq!(read(&plan, &project), Err(QifError::NoResults));
    assert_eq!(read("<root/>", &project), Err(QifError::NotQif));
    assert!(matches!(
        read("<QIFDocument><a></QIFDocument>", &project),
        Err(QifError::NotXml(_))
    ));
    assert!(matches!(read("", &project), Err(QifError::NotXml(_))));

    let unit = |linear: &str, angular: &str, tag: &str| {
        format!(
            r"<QIFDocument><FileUnits><PrimaryUnits>{linear}{angular}</PrimaryUnits></FileUnits>
<Characteristics><CharacteristicItems><{tag}CharacteristicItem id='1'><Name>3</Name></{tag}CharacteristicItem></CharacteristicItems></Characteristics>
<MeasurementResultsSet><MeasurementResults><InspectionTraceability><SerialNumber>A</SerialNumber></InspectionTraceability>
<{tag}CharacteristicMeasurement><CharacteristicItemId>1</CharacteristicItemId><Value>1</Value></{tag}CharacteristicMeasurement>
</MeasurementResults></MeasurementResultsSet></QIFDocument>"
        )
    };
    assert!(matches!(
        read(
            &unit(
                "<LinearUnit><UnitName>furlong</UnitName></LinearUnit>",
                "",
                "Linear"
            ),
            &project
        ),
        Err(QifError::Unit(_))
    ));
    // Radians are not read for an angle, degrees are.
    let radian = "<AngularUnit><SIUnitName>radian</SIUnitName></AngularUnit>";
    assert!(matches!(
        read(&unit("", radian, "AngleOfIntersection"), &project),
        Err(QifError::Unit(_))
    ));
    let degree = "<AngularUnit><UnitName>degree</UnitName></AngularUnit>";
    assert!(read(&unit("", degree, "AngleOfIntersection"), &project).is_ok());
}

/// No entity is expanded and nothing outside the file is read: a document type declaration is
/// refused, entities or not.
#[test]
fn a_document_type_declaration_is_refused() {
    let project = fixture::project();
    let laughs = r#"<?xml version="1.0"?>
<!DOCTYPE QIFDocument [
  <!ENTITY a "aaaaaaaaaa">
  <!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">
  <!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">
]>
<QIFDocument><MeasurementResults>&c;</MeasurementResults></QIFDocument>"#;
    assert_eq!(read(laughs, &project), Err(QifError::Dtd));
    let external = r#"<?xml version="1.0"?>
<!DOCTYPE QIFDocument SYSTEM "file:///etc/passwd">
<QIFDocument/>"#;
    assert_eq!(read(external, &project), Err(QifError::Dtd));
    let entity =
        r#"<!DOCTYPE x [<!ENTITY e SYSTEM "file:///etc/passwd">]><QIFDocument>&e;</QIFDocument>"#;
    assert_eq!(read(entity, &project), Err(QifError::Dtd));
}

#[test]
fn hostile_documents_do_not_hang_or_crash() {
    let project = fixture::project();
    let deep = format!(
        "<QIFDocument>{}{}</QIFDocument>",
        "<a>".repeat(200_000),
        "</a>".repeat(200_000)
    );
    assert_eq!(read(&deep, &project), Err(QifError::TooDeep));
    let wide = format!("<QIFDocument>{}</QIFDocument>", "<a/>".repeat(100_000));
    assert_eq!(read(&wide, &project), Err(QifError::NoResults));
}

/// Through the file reader: told apart by its first character, a byte order mark and a
/// Windows-1252 file are read, and the size limit is the one of the other imports.
#[test]
fn the_file_reader_takes_a_qif_document() {
    let project = fixture::project();
    let text = qif::document(&project, true);
    let targets = QifTargets::of(&without_results(&project));
    let file = read_result_file_for(text.as_bytes(), &targets).unwrap();
    assert_eq!(file.kind, FileKind::Qif);
    assert_eq!(file.table.cell(0, 0), "Characteristic");
    assert_eq!(file.table.width(), 3);
    let with_bom = [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat();
    assert_eq!(
        read_result_file_for(&with_bom, &targets).unwrap().table,
        file.table
    );
    // Without a project the item names still match by number.
    assert_eq!(
        read_result_file(text.as_bytes()).unwrap().kind,
        FileKind::Qif
    );

    let latin = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<QIFDocument><MeasurementResultsSet><MeasurementResults><InspectionTraceability><SerialNumber>T\u{e4}il</SerialNumber></InspectionTraceability></MeasurementResults></MeasurementResultsSet></QIFDocument>";
    let bytes: Vec<u8> = latin
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap())
        .collect();
    assert!(read_result_file(&bytes).is_ok());

    assert!(matches!(
        read_result_file(b"<?xml version=\"1.0\"?><x/>"),
        Err(ResultFileError::Qif(QifError::NotQif))
    ));
    let mut big = vec![b' '; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    big[0] = b'<';
    assert_eq!(read_result_file(&big), Err(ResultFileError::TooLarge));
}

/// Results on cells that hold different ones are conflicts, as for a CSV file; equal ones are
/// unchanged. Results of other kinds of characteristic are kept apart by the plan.
#[test]
fn results_of_the_same_project_are_all_unchanged() {
    let project = fixture::project();
    let text = qif::document(&project, true);
    let table = read(&text, &project).unwrap();
    let plan = plan_import(
        &project,
        &table,
        &qif::import_mapping(),
        ConflictPolicy::Skip,
    );
    let measurements = project.results.len();
    let inch = project
        .characteristics
        .iter()
        .find(|c| c.unit == Some(dimo_core::Unit::In))
        .unwrap()
        .id;
    let inch_cells = project
        .results
        .iter()
        .filter(|r| r.characteristic == inch)
        .count();
    // Every cell is the same value; those of the inch characteristic differ in their digits
    // only after the round trip through millimetres, which the plan counts as conflicts.
    assert_eq!(
        plan.preview.unchanged as usize + plan.preview.conflicts as usize,
        measurements
    );
    assert!(plan.preview.conflicts as usize <= inch_cells);
    assert_eq!(plan.preview.new_parts, Vec::<String>::new());
}
