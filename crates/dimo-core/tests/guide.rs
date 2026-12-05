//! Progress of the guided example (NFR-UX-02, R.8): every step follows what the project holds.

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.

mod common;

use dimo_core::characteristic::FieldValue;
use dimo_core::decimal::parse_decimal;
use dimo_core::derivation::DerivationRule;
use dimo_core::{
    Command, Document, GuideStep, ReportInfoField, ResultEntry, Sha256Hex, ToleranceDerivation,
    guide_progress,
};

fn done(document: &Document, demo: &Sha256Hex) -> Vec<GuideStep> {
    guide_progress(Some(document.project()), demo)
        .steps
        .into_iter()
        .filter(|s| s.done)
        .map(|s| s.step)
        .collect()
}

#[test]
fn steps_follow_the_project_and_undo() {
    let mut env = common::env();
    let project = common::project(&mut env);
    let demo = project.revisions[0].sha256;
    let mut document = Document::new(project);

    let none = guide_progress(None, &demo);
    assert!(!none.on_demo && !none.complete);
    assert_eq!(none.steps.len(), GuideStep::ALL.len());
    assert!(none.steps.iter().all(|s| !s.done));

    assert_eq!(done(&document, &demo), [GuideStep::OpenDemo]);

    // A balloon placed by hand, without limits.
    let add = common::add_at(document.project(), 100.0, 100.0, Vec::new());
    document.execute(add, &mut env).unwrap();
    assert_eq!(
        done(&document, &demo),
        [GuideStep::OpenDemo, GuideStep::PlaceBalloon]
    );

    // Limits with their rule.
    let id = document.project().characteristics[0].id;
    document
        .execute(
            Command::UpdateFields {
                ids: vec![id],
                values: vec![
                    FieldValue::Nominal(parse_decimal("10").into()),
                    FieldValue::UpperDev(parse_decimal("0.1").into()),
                    FieldValue::LowerDev(parse_decimal("-0.1").into()),
                    FieldValue::Derivation(Some(ToleranceDerivation::new(
                        DerivationRule::Explicit,
                    ))),
                ],
            },
            &mut env,
        )
        .unwrap();
    assert!(done(&document, &demo).contains(&GuideStep::Tolerance));

    // A measured value.
    document
        .execute(Command::AddSamples { count: 1 }, &mut env)
        .unwrap();
    assert!(!done(&document, &demo).contains(&GuideStep::Measure));
    let sample = document.project().samples[0].id;
    document
        .execute(
            Command::SetResults {
                results: vec![ResultEntry {
                    sample,
                    characteristic: id,
                    text: "10.02".into(),
                    comment: None,
                }],
            },
            &mut env,
        )
        .unwrap();
    assert!(done(&document, &demo).contains(&GuideStep::Measure));

    // A report export stores the report date.
    document
        .execute(
            Command::UpdateReportInfo {
                values: vec![ReportInfoField::ReportDate("2026-12-05".into())],
            },
            &mut env,
        )
        .unwrap();
    assert!(done(&document, &demo).contains(&GuideStep::Report));
    // Box select is the one step left.
    let progress = guide_progress(Some(document.project()), &demo);
    assert!(!progress.complete);
    assert_eq!(
        progress
            .steps
            .iter()
            .filter(|s| !s.done)
            .map(|s| s.step)
            .collect::<Vec<_>>(),
        [GuideStep::BoxSelect]
    );

    // Undo takes the step back.
    document.undo(&mut env).unwrap();
    assert!(!done(&document, &demo).contains(&GuideStep::Report));
}

#[test]
fn another_drawing_has_no_step_done() {
    let mut env = common::env();
    let project = common::project(&mut env);
    let other = Sha256Hex::from_bytes(&[9; 32]);
    let mut document = Document::new(project);
    let add = common::add_at(document.project(), 100.0, 100.0, Vec::new());
    document.execute(add, &mut env).unwrap();
    let progress = guide_progress(Some(document.project()), &other);
    assert!(!progress.on_demo);
    assert!(progress.steps.iter().all(|s| !s.done));
}
