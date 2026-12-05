//! The review queue (A.10, FR-REV-01, FR-REV-02, FR-REV-04, FR-REV-07): states, the order
//! lowest confidence first with a stable tie order, filters, counts, the backlog that export
//! warns about, and the batch commands built from the project.

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.

mod common;

use dimo_core::characteristic::FieldValue;
use dimo_core::review::{ReviewBatch, ReviewBatchSizes, batch_command, batch_sizes};
use dimo_core::{
    BalloonPlacement, CharacteristicKind, CharacteristicStatus, Command, Confidence,
    ConfidenceField, Document, FieldConfidence, FixedEnvironment, OrientedBox, Origin, Permille,
    Point, Proposal, ProposalId, ReviewFilter, ReviewItem, ReviewStateFilter, RevisionId, SheetId,
    Size, SourceRegion, TextSource, review_backlog, review_queue,
};
use uuid::Uuid;

fn fresh() -> (Document, FixedEnvironment) {
    let mut env = common::env();
    let doc = Document::new(common::project(&mut env));
    (doc, env)
}

fn permille(value: u16) -> Permille {
    Permille::new(value).unwrap()
}

/// A proposal on `sheet` at `(x, y)` with an overall confidence (and a weak tolerance field
/// when the overall value is below 500).
fn proposal(sheet: SheetId, x: f64, y: f64, confidence: Option<u16>) -> Proposal {
    let region = OrientedBox {
        center: Point { x, y },
        size: Size {
            width: 30.0,
            height: 8.0,
        },
        angle: 0.0,
    };
    let source = SourceRegion {
        sheet,
        region,
        text_source: TextSource::PdfText,
        raw_text: Some("10".into()),
    };
    let placement = BalloonPlacement {
        position: Point {
            x: x - 30.0,
            y: y - 30.0,
        },
        anchor: Point { x: x - 15.0, y },
    };
    Proposal {
        kind: CharacteristicKind::Linear,
        requirement_text: format!("p{x}/{y}"),
        confidence: confidence.map(|overall| {
            Confidence::new(
                permille(overall),
                [
                    FieldConfidence {
                        field: ConfidenceField::Nominal,
                        value: permille(950),
                    },
                    FieldConfidence {
                        field: ConfidenceField::Tolerance,
                        value: permille(if overall < 500 { 400 } else { 900 }),
                    },
                ],
            )
        }),
        ..Proposal::new(source, Origin::AutoDetect, placement)
    }
}

fn add(
    doc: &mut Document,
    env: &mut FixedEnvironment,
    proposals: Vec<Proposal>,
) -> Vec<ProposalId> {
    doc.execute(
        Command::AddProposals {
            proposals,
            links: Vec::new(),
        },
        env,
    )
    .unwrap();
    doc.project().proposals.iter().map(|p| p.id).collect()
}

fn texts(doc: &Document, filter: &ReviewFilter) -> Vec<String> {
    review_queue(doc.project(), filter)
        .entries
        .into_iter()
        .map(|e| e.requirement_text)
        .collect()
}

#[test]
fn lowest_confidence_first_ties_by_sheet_and_position() {
    let (mut doc, mut env) = fresh();
    let s0 = common::sheet(doc.project(), 0);
    let s1 = common::sheet(doc.project(), 1);
    add(
        &mut doc,
        &mut env,
        vec![
            proposal(s0, 100.0, 100.0, Some(900)),
            proposal(s1, 100.0, 50.0, Some(300)),
            proposal(s0, 300.0, 200.0, Some(300)),
            proposal(s0, 50.0, 200.0, Some(300)),
            proposal(s0, 400.0, 100.0, None),
            proposal(s0, 200.0, 100.0, Some(300)),
        ],
    );
    // No confidence counts as 0; ties: sheet 0 before sheet 1, then top to bottom, then left
    // to right.
    assert_eq!(
        texts(&doc, &ReviewFilter::default()),
        [
            "p400/100", "p200/100", "p50/200", "p300/200", "p100/50", "p100/100"
        ]
    );
    // The order does not depend on the order in the project.
    let mut reversed = doc.project().clone();
    reversed.proposals.reverse();
    let again: Vec<String> = review_queue(&reversed, &ReviewFilter::default())
        .entries
        .into_iter()
        .map(|e| e.requirement_text)
        .collect();
    assert_eq!(again, texts(&doc, &ReviewFilter::default()));

    let queue = review_queue(doc.project(), &ReviewFilter::default());
    let weak = &queue.entries[1];
    assert_eq!(weak.state, CharacteristicStatus::Proposed);
    assert_eq!(weak.low_fields, [ConfidenceField::Tolerance]);
    assert_eq!(weak.sheet, Some(s0));
    assert!(weak.region.is_some());
    assert_eq!(queue.entries[5].low_fields, []);
}

#[test]
fn states_filters_and_counts_follow_the_project() {
    let (mut doc, mut env) = fresh();
    let s0 = common::sheet(doc.project(), 0);
    let s1 = common::sheet(doc.project(), 1);
    let ids = add(
        &mut doc,
        &mut env,
        vec![
            proposal(s0, 100.0, 100.0, Some(700)),
            proposal(s0, 200.0, 100.0, Some(800)),
            proposal(s1, 100.0, 100.0, Some(600)),
            proposal(s1, 200.0, 100.0, Some(950)),
        ],
    );
    // A characteristic placed by hand: accepted, no confidence, no region, on its balloon's
    // sheet.
    let manual = common::add_at(
        doc.project(),
        50.0,
        400.0,
        vec![FieldValue::RequirementText("manual".into())],
    );
    doc.execute(manual, &mut env).unwrap();
    doc.execute(
        Command::AcceptPending {
            ids: vec![ids[0]],
            insert_after: None,
        },
        &mut env,
    )
    .unwrap();
    doc.execute(
        Command::SetProposalsRejected {
            ids: vec![ids[2]],
            rejected: true,
        },
        &mut env,
    )
    .unwrap();
    let accepted = doc
        .project()
        .characteristics
        .iter()
        .find(|c| c.requirement_text == "p100/100")
        .unwrap()
        .id;
    doc.execute(
        Command::SetStatus {
            ids: vec![accepted],
            status: CharacteristicStatus::Verified,
        },
        &mut env,
    )
    .unwrap();

    let queue = review_queue(doc.project(), &ReviewFilter::default());
    // Open: the manual characteristic (no confidence, first), then proposal 2.
    assert_eq!(
        queue
            .entries
            .iter()
            .map(|e| (e.requirement_text.as_str(), e.state))
            .collect::<Vec<_>>(),
        [
            ("manual", CharacteristicStatus::Accepted),
            ("p200/100", CharacteristicStatus::Proposed),
            ("p200/100", CharacteristicStatus::Proposed),
        ]
    );
    let manual_entry = &queue.entries[0];
    assert!(matches!(
        manual_entry.item,
        ReviewItem::Characteristic { .. }
    ));
    assert_eq!(manual_entry.sheet, Some(s0));
    assert_eq!(manual_entry.region, None);
    assert_eq!(manual_entry.number.as_deref(), Some("1"));
    assert_eq!(queue.total.proposed, 2);
    assert_eq!(queue.total.accepted, 1);
    assert_eq!(queue.total.verified, 1);
    assert_eq!(queue.total.rejected, 1);
    assert_eq!(queue.total.open(), 3);

    let sheet1 = ReviewFilter {
        sheet: Some(s1),
        state: ReviewStateFilter::All,
    };
    let on_sheet1 = review_queue(doc.project(), &sheet1);
    assert_eq!(on_sheet1.entries.len(), 2);
    assert_eq!(on_sheet1.counts.rejected, 1);
    assert_eq!(on_sheet1.counts.proposed, 1);
    assert_eq!(on_sheet1.counts.accepted, 0);
    assert_eq!(on_sheet1.total, queue.total);

    for (state, expected) in [
        (ReviewStateFilter::Verified, vec!["p100/100"]),
        (ReviewStateFilter::Rejected, vec!["p100/100"]),
        (ReviewStateFilter::Accepted, vec!["manual"]),
    ] {
        let filter = ReviewFilter { sheet: None, state };
        assert_eq!(texts(&doc, &filter), expected, "{state:?}");
    }

    let backlog = review_backlog(doc.project());
    assert_eq!((backlog.unverified, backlog.pending), (1, 2));
    assert!(!backlog.is_empty());
}

#[test]
fn batch_commands_are_built_from_the_project() {
    let (mut doc, mut env) = fresh();
    let s0 = common::sheet(doc.project(), 0);
    let s1 = common::sheet(doc.project(), 1);
    let ids = add(
        &mut doc,
        &mut env,
        vec![
            proposal(s0, 300.0, 100.0, Some(950)),
            proposal(s0, 100.0, 100.0, Some(900)),
            proposal(s0, 100.0, 300.0, Some(899)),
            proposal(s0, 100.0, 400.0, None),
            proposal(s1, 100.0, 100.0, Some(990)),
        ],
    );
    let project = doc.project().clone();
    // Accept above: at least the threshold, never without a confidence, in reading order.
    assert_eq!(
        batch_command(
            &project,
            ReviewBatch::AcceptAbove {
                threshold: permille(900),
                sheet: Some(s0)
            }
        ),
        Some(Command::AcceptPending {
            ids: vec![ids[1], ids[0]],
            insert_after: None
        })
    );
    assert_eq!(
        batch_command(
            &project,
            ReviewBatch::AcceptAbove {
                threshold: permille(1000),
                sheet: None
            }
        ),
        None
    );
    let reject = batch_command(&project, ReviewBatch::RejectSheet { sheet: s0 }).unwrap();
    assert_eq!(
        reject,
        Command::SetProposalsRejected {
            ids: vec![ids[1], ids[0], ids[2], ids[3]],
            rejected: true
        }
    );
    assert_eq!(
        batch_command(&project, ReviewBatch::DiscardRejected { sheet: None }),
        None
    );
    doc.execute(reject, &mut env).unwrap();
    // Rejected proposals are not accepted by the batch and can be discarded.
    assert_eq!(
        batch_command(
            doc.project(),
            ReviewBatch::AcceptAbove {
                threshold: permille(0),
                sheet: None
            }
        ),
        Some(Command::AcceptPending {
            ids: vec![ids[4]],
            insert_after: None
        })
    );
    let discard = batch_command(doc.project(), ReviewBatch::DiscardRejected { sheet: None });
    assert_eq!(
        discard,
        Some(Command::DiscardProposals {
            ids: vec![ids[1], ids[0], ids[2], ids[3]]
        })
    );
    doc.execute(discard.unwrap(), &mut env).unwrap();
    assert_eq!(doc.project().proposals.len(), 1);
}

#[test]
fn batch_sizes_count_what_the_batch_commands_act_on() {
    let (mut doc, mut env) = fresh();
    let s0 = common::sheet(doc.project(), 0);
    let s1 = common::sheet(doc.project(), 1);
    let ids = add(
        &mut doc,
        &mut env,
        vec![
            proposal(s0, 300.0, 100.0, Some(950)),
            proposal(s0, 100.0, 300.0, Some(899)),
            proposal(s0, 100.0, 400.0, None),
            proposal(s1, 100.0, 100.0, Some(990)),
        ],
    );
    doc.execute(
        Command::SetProposalsRejected {
            ids: vec![ids[1]],
            rejected: true,
        },
        &mut env,
    )
    .unwrap();
    let sizes = batch_sizes(doc.project(), permille(900), None, Some(s0));
    assert_eq!(
        sizes,
        ReviewBatchSizes {
            accept_above: 2,
            reject_sheet: 2,
            discard_rejected: 1,
        }
    );
    let on_sheet1 = batch_sizes(doc.project(), permille(0), Some(s1), None);
    assert_eq!(
        on_sheet1,
        ReviewBatchSizes {
            accept_above: 1,
            reject_sheet: 0,
            discard_rejected: 0,
        }
    );
}

#[test]
fn characteristics_of_an_older_revision_show_on_the_current_sheet() {
    let (mut doc, mut env) = fresh();
    let s0 = common::sheet(doc.project(), 0);
    let ids = add(
        &mut doc,
        &mut env,
        vec![
            proposal(s0, 100.0, 100.0, Some(700)),
            proposal(s0, 200.0, 100.0, Some(800)),
        ],
    );
    doc.execute(
        Command::AcceptPending {
            ids,
            insert_after: None,
        },
        &mut env,
    )
    .unwrap();
    // A new revision with new sheet IDs, as a revision import makes it: the sources still name
    // the old sheet, the balloon of the first characteristic moved to the new one.
    let mut project = doc.project().clone();
    let mut revision = project.revisions[0].clone();
    revision.id = RevisionId::from_uuid(Uuid::from_u128(0xa10_0001));
    for (i, sheet) in revision.sheets.iter_mut().enumerate() {
        sheet.id = SheetId::from_uuid(Uuid::from_u128(0xa10_0100 + i as u128));
    }
    let new_sheet = revision.sheets[0].id;
    project.current_revision = revision.id;
    project.revisions.push(revision);
    let moved = project
        .characteristics
        .iter()
        .find(|c| c.requirement_text == "p100/100")
        .unwrap()
        .id;
    for balloon in &mut project.balloons {
        if balloon.characteristic == moved {
            balloon.sheet = new_sheet;
        }
    }
    let queue = review_queue(&project, &ReviewFilter::default());
    let entry = |text: &str| {
        queue
            .entries
            .iter()
            .find(|e| e.requirement_text == text)
            .unwrap()
    };
    // The balloon on the current sheet wins over a source on the old one.
    assert_eq!(entry("p100/100").sheet, Some(new_sheet));
    assert_eq!(entry("p100/100").region, None);
    // Without anything on the current revision, the old source is kept.
    assert_eq!(entry("p200/100").sheet, Some(s0));
    assert!(entry("p200/100").region.is_some());
    let current = ReviewFilter {
        sheet: Some(new_sheet),
        state: ReviewStateFilter::Open,
    };
    assert_eq!(texts_of(&project, &current), ["p100/100"]);
}

fn texts_of(project: &dimo_core::Project, filter: &ReviewFilter) -> Vec<String> {
    review_queue(project, filter)
        .entries
        .into_iter()
        .map(|e| e.requirement_text)
        .collect()
}
