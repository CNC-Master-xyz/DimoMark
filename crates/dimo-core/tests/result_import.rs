//! Result import planning (FR-MEA-04): both layouts, conflicts, decimal signs, refusals, and
//! that the planned command is one undo step.

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.
#![allow(
    clippy::too_many_lines,
    reason = "each test walks one table through the planner"
)]

mod common;

use dimo_core::characteristic::FieldValue;
use dimo_core::decimal::parse_decimal;
use dimo_core::{
    CharId, CharacteristicStatus, Command, ConflictPolicy, DecimalSign, Document, FixedEnvironment,
    ImportIssueReason, ImportLayout, ImportMapping, MappingProblem, ResultEntry, ResultSource,
    ResultTable, plan_import,
};

/// Characteristics 1 and 2 with limits, 3 without (attribute), 4 rejected. Part "S1" has
/// results 8.05 and 20.00 for 1 and 2.
fn fixture() -> (Document, FixedEnvironment, [CharId; 4]) {
    let mut env = common::env();
    let mut doc = Document::new(common::project(&mut env));
    for (i, nominal) in ["8", "20"].into_iter().enumerate() {
        let command = common::add_at(
            doc.project(),
            50.0 + 100.0 * i as f64,
            50.0,
            vec![
                FieldValue::Nominal(parse_decimal(nominal).into()),
                FieldValue::UpperDev(parse_decimal("0.1").into()),
                FieldValue::LowerDev(parse_decimal("-0.1").into()),
            ],
        );
        doc.execute(command, &mut env).unwrap();
    }
    for x in [250.0, 350.0] {
        let command = common::add_at(doc.project(), x, 50.0, vec![]);
        doc.execute(command, &mut env).unwrap();
    }
    let ids = [0, 1, 2, 3].map(|i| doc.project().characteristics[i].id);
    doc.execute(
        Command::SetStatus {
            ids: vec![ids[3]],
            status: CharacteristicStatus::Rejected,
        },
        &mut env,
    )
    .unwrap();
    doc.execute(Command::AddSamples { count: 1 }, &mut env)
        .unwrap();
    let sample = doc.project().samples[0].id;
    // The part of the fixture is called S1.
    doc.execute(
        Command::UpdateSample {
            sample,
            values: vec![dimo_core::SampleField::Serial("S1".into())],
        },
        &mut env,
    )
    .unwrap();
    doc.execute(
        Command::SetResults {
            results: vec![
                ResultEntry {
                    sample,
                    characteristic: ids[0],
                    text: "8.05".into(),
                    comment: None,
                },
                ResultEntry {
                    sample,
                    characteristic: ids[1],
                    text: "20.00".into(),
                    comment: None,
                },
            ],
        },
        &mut env,
    )
    .unwrap();
    (doc, env, ids)
}

fn table(rows: &[&[&str]]) -> ResultTable {
    ResultTable::new(
        rows.iter()
            .map(|r| r.iter().map(|c| (*c).to_owned()).collect())
            .collect(),
    )
}

fn by_part(characteristic_rows: bool) -> ImportMapping {
    if characteristic_rows {
        ImportMapping::default()
    } else {
        ImportMapping {
            layout: ImportLayout::MeasurementRows,
            header_row: Some(1),
            characteristic_column: 1,
            serial_column: 0,
            value_column: 2,
            ..ImportMapping::default()
        }
    }
}

fn reasons(plan: &dimo_core::ImportPlan) -> Vec<(ImportIssueReason, u32, Option<u32>)> {
    plan.preview
        .issues
        .iter()
        .map(|i| (i.reason, i.row, i.column))
        .collect()
}

/// One row per characteristic: matching, unmatched rows, bad values, conflicts, new parts, and
/// one undo step that restores the project exactly.
#[test]
fn characteristic_rows_import_and_undo() {
    let (mut doc, mut env, ids) = fixture();
    let t = table(&[
        &["No", "S1", "S2"],
        &["1", "8,02", "7,99"],
        &["2", "20.00", "abc"],
        &["3", "ok", "x"],
        &["9", "1", "1"],
        &["4", "1", "1"],
        &["", "5", ""],
        &["", "", ""],
    ]);
    let skip = plan_import(doc.project(), &t, &by_part(true), ConflictPolicy::Skip);
    let p = &skip.preview;
    assert_eq!(p.problem, None);
    assert_eq!(
        (p.rows, p.matched_rows, p.unmatched_rows, p.invalid_values),
        (6, 3, 3, 1)
    );
    assert_eq!((p.conflicts, p.unchanged, p.results), (1, 1, 3));
    assert_eq!(p.new_parts, ["S2"]);
    assert_eq!(p.conflict_cells.len(), 1);
    assert_eq!(p.conflict_cells[0].serial, "S1");
    assert_eq!(p.conflict_cells[0].number, "1");
    assert_eq!(p.conflict_cells[0].row, 2);
    assert_eq!(
        reasons(&skip),
        [
            (ImportIssueReason::NotANumber, 3, Some(2)),
            (ImportIssueReason::UnknownCharacteristic, 5, Some(0)),
            (ImportIssueReason::NotMeasured, 6, Some(0)),
            (ImportIssueReason::EmptyNumber, 7, Some(0)),
        ]
    );
    assert_eq!(skip.samples.len(), 1);

    let replace = plan_import(doc.project(), &t, &by_part(true), ConflictPolicy::Replace);
    assert_eq!(replace.preview.results, 4);
    assert_eq!(replace.preview.conflicts, 1);

    let before = doc.project().clone();
    let command = replace.command("run 7.csv").unwrap();
    doc.execute(command, &mut env).unwrap();
    let project = doc.project();
    project.check_measurements().unwrap();
    assert_eq!(project.samples.len(), 2);
    assert_eq!(project.samples[1].serial, "S2");
    let s1 = project.samples[0].id;
    let cell = |sample, characteristic| dimo_core::ResultCell {
        sample,
        characteristic,
    };
    let replaced = project.result(cell(s1, ids[0])).unwrap();
    assert_eq!(
        serde_json::to_value(replaced.value).unwrap()["value"],
        "8.02"
    );
    assert_eq!(
        replaced.source,
        ResultSource::Import {
            file_name: "run 7.csv".into(),
            row: 2
        }
    );
    // The unchanged cell was not touched.
    assert_eq!(
        project.result(cell(s1, ids[1])).unwrap().source,
        ResultSource::Manual
    );
    assert_eq!(project.results.len(), 5);
    assert!(doc.undo(&mut env).is_ok());
    assert_eq!(doc.project(), &before, "one undo restores exactly");
}

/// Skipping keeps the existing result and writes only the new cells.
#[test]
fn skipping_conflicts_keeps_existing_results() {
    let (mut doc, mut env, ids) = fixture();
    let t = table(&[&["No", "S1"], &["1", "9.99"], &["3", "ok"]]);
    let plan = plan_import(doc.project(), &t, &by_part(true), ConflictPolicy::Skip);
    assert_eq!((plan.preview.conflicts, plan.preview.results), (1, 1));
    assert!(plan.samples.is_empty());
    doc.execute(plan.command("a.csv").unwrap(), &mut env)
        .unwrap();
    let s1 = doc.project().samples[0].id;
    let kept = doc
        .project()
        .result(dimo_core::ResultCell {
            sample: s1,
            characteristic: ids[0],
        })
        .unwrap();
    assert_eq!(serde_json::to_value(kept.value).unwrap()["value"], "8.05");
}

/// One row per measurement: serials in a column, duplicates, empty serial, empty value.
#[test]
fn measurement_rows_import() {
    let (doc, _, ids) = fixture();
    let t = table(&[
        &["Teil", "Merkmal", "Wert"],
        &["SN-1", "1", "8.01"],
        &["SN-1", "2", "20.05"],
        &["SN-2", "1", "7.9"],
        &["SN-2", "1", "7.8"],
        &["", "1", "8"],
        &["SN-3", "2", ""],
        &["S1", "2", "20,00"],
        &["SN-4", "x", "1"],
    ]);
    let plan = plan_import(doc.project(), &t, &by_part(false), ConflictPolicy::Skip);
    let p = &plan.preview;
    assert_eq!(p.problem, None);
    assert_eq!((p.rows, p.matched_rows, p.unmatched_rows), (8, 6, 2));
    assert_eq!((p.duplicates, p.unchanged, p.results), (1, 1, 3));
    assert_eq!(p.new_parts, ["SN-1", "SN-2"]);
    assert_eq!(
        reasons(&plan),
        [
            (ImportIssueReason::DuplicateCell, 5, Some(2)),
            (ImportIssueReason::EmptySerial, 6, Some(0)),
            (ImportIssueReason::UnknownCharacteristic, 9, Some(1)),
        ]
    );
    let rows: Vec<u32> = plan.results.iter().map(|r| r.row).collect();
    assert_eq!(rows, [2, 3, 4], "rows are the rows of the file");
    assert_eq!(plan.results[0].characteristic, ids[0]);
}

/// A header row above the data, no header at all, and a title line.
#[test]
fn the_header_row_decides_where_data_starts() {
    let (doc, _, _) = fixture();
    let rows: &[&[&str]] = &[
        &["Report 12"],
        &["Part", "No", "Value"],
        &["SN-1", "1", "8.01"],
    ];
    let mapping = ImportMapping {
        header_row: Some(2),
        ..by_part(false)
    };
    let plan = plan_import(doc.project(), &table(rows), &mapping, ConflictPolicy::Skip);
    assert_eq!(plan.preview.results, 1);
    assert_eq!(plan.results[0].row, 3);

    let headless = ImportMapping {
        header_row: None,
        ..by_part(false)
    };
    let data = table(&[&["SN-1", "1", "8.01"], &["SN-1", "2", "20.1"]]);
    let plan = plan_import(doc.project(), &data, &headless, ConflictPolicy::Skip);
    assert_eq!(plan.preview.results, 2);
    assert_eq!(plan.results[0].row, 1);
}

/// The decimal sign of the mapping decides what a text means.
#[test]
fn the_decimal_sign_is_checked() {
    let (doc, _, _) = fixture();
    let data = table(&[&["No", "S2"], &["1", "8,02"], &["2", "1.234,5"]]);
    let run = |decimal| {
        let mapping = ImportMapping {
            decimal,
            ..ImportMapping::default()
        };
        let plan = plan_import(doc.project(), &data, &mapping, ConflictPolicy::Skip);
        let texts: Vec<String> = plan.results.iter().map(|r| r.text.clone()).collect();
        (plan.preview.invalid_values, texts)
    };
    assert_eq!(
        run(DecimalSign::Comma),
        (0, vec!["8.02".into(), "1234.5".into()])
    );
    assert_eq!(run(DecimalSign::Point).0, 2);
    assert_eq!(
        run(DecimalSign::Auto),
        (0, vec!["8,02".into(), "1234.5".into()])
    );
}

/// A mapping that does not fit the table is reported, nothing is planned.
#[test]
fn mapping_problems_are_reported() {
    let (doc, _, _) = fixture();
    let data = table(&[&["No", "S1", "S2"], &["1", "8", "8"]]);
    let cases: [(ImportMapping, MappingProblem); 8] = [
        (
            ImportMapping {
                header_row: None,
                ..by_part(true)
            },
            MappingProblem::NoHeaderRow,
        ),
        (
            ImportMapping {
                header_row: Some(5),
                ..by_part(true)
            },
            MappingProblem::HeaderRowOutOfRange,
        ),
        (
            ImportMapping {
                header_row: Some(0),
                ..by_part(true)
            },
            MappingProblem::HeaderRowOutOfRange,
        ),
        (
            ImportMapping {
                characteristic_column: 7,
                ..by_part(true)
            },
            MappingProblem::ColumnOutOfRange,
        ),
        (
            ImportMapping {
                first_value_column: 9,
                ..by_part(true)
            },
            MappingProblem::NoPartColumns,
        ),
        (
            ImportMapping {
                serial_column: 1,
                value_column: 1,
                ..by_part(false)
            },
            MappingProblem::SameColumn,
        ),
        (
            ImportMapping {
                value_column: 9,
                ..by_part(false)
            },
            MappingProblem::ColumnOutOfRange,
        ),
        (by_part(true), MappingProblem::NoPartColumns),
    ];
    for (i, (mapping, want)) in cases.into_iter().enumerate() {
        // The last case has no header texts.
        let t = if i == 7 {
            table(&[&["No", "", ""], &["1", "8", "8"]])
        } else {
            data.clone()
        };
        let plan = plan_import(doc.project(), &t, &mapping, ConflictPolicy::Skip);
        assert_eq!(plan.preview.problem, Some(want), "case {i}");
        assert!(plan.results.is_empty() && plan.command("a.csv").is_none());
    }
    let empty = plan_import(
        doc.project(),
        &ResultTable::default(),
        &ImportMapping::default(),
        ConflictPolicy::Skip,
    );
    assert_eq!(empty.preview.problem, Some(MappingProblem::EmptyFile));
}

/// A repeated serial in the header is left out, and a column range limits the parts.
#[test]
fn part_columns_follow_the_range_and_header() {
    let (doc, _, _) = fixture();
    let data = table(&[
        &["No", "Nominal", "A", "A", "B", "C"],
        &["1", "8", "8.01", "8.02", "8.03", "8.04"],
    ]);
    let mapping = ImportMapping {
        first_value_column: 2,
        last_value_column: Some(4),
        ..ImportMapping::default()
    };
    let plan = plan_import(doc.project(), &data, &mapping, ConflictPolicy::Skip);
    assert_eq!(plan.preview.new_parts, ["A", "B"]);
    assert_eq!(plan.preview.results, 2);
    assert_eq!(
        reasons(&plan),
        [(ImportIssueReason::DuplicateSerial, 1, Some(3))]
    );
}

/// The project holds at most 500 parts.
#[test]
fn too_many_parts_are_refused() {
    let (mut doc, mut env, _) = fixture();
    doc.execute(Command::AddSamples { count: 100 }, &mut env)
        .unwrap();
    for _ in 0..3 {
        doc.execute(Command::AddSamples { count: 100 }, &mut env)
            .unwrap();
    }
    doc.execute(Command::AddSamples { count: 99 }, &mut env)
        .unwrap();
    assert_eq!(doc.project().samples.len(), 500);
    let data = table(&[&["No", "NEW"], &["1", "8"]]);
    let plan = plan_import(
        doc.project(),
        &data,
        &ImportMapping::default(),
        ConflictPolicy::Skip,
    );
    assert_eq!(plan.preview.problem, Some(MappingProblem::TooManyParts));
    assert!(plan.results.is_empty());
}
