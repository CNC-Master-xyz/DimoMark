//! Data model version 5 (alpha task A.0, ADR 0011): pending proposals (ADR 0006, FR-REV-01,
//! FR-REV-04, FR-REV-06), the new characteristic fields (FR-CHR-03, FR-CHR-06, FR-GDT-01,
//! FR-REC-05), title block and ignored regions (FR-DOC-08, FR-REV-05), imported results
//! (FR-MEA-04), drawing revisions (FR-RVC-01, FR-RVC-03) and profiles (FR-SET-01).
//!
//! Every command runs through [`run_step`]: it must survive JSON, undo must give back exactly the
//! project before and redo the project after.

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.
#![allow(
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    reason = "each test walks one entity through its commands; helpers take commands by value"
)]

mod common;

use dimo_core::characteristic::FieldValue;
use dimo_core::decimal::parse_decimal;
use dimo_core::{
    BalloonPlacement, BalloonTransfer, Change, ChangeSource, CharId, CharacteristicField,
    CharacteristicKind, CharacteristicStatus, Classification, Command, CommandError, Confidence,
    ConfidenceField, DatumReference, DimensionRole, Document, DrawingRevision, Environment,
    FieldConfidence, FieldError, FixedEnvironment, FrameKind, FrameSegment, GeometricFrame,
    GeometricSymbol, IgnoredRegion, ImportSample, ImportedResult, ImportedSample, LinkKind,
    LinkTarget, LockReason, MultiInstance, NumberingSettings, OrientedBox, Origin, Patch, Permille,
    Point, Profile, ProfileDecimalRule, Project, Proposal, ProposalId, ProposalLink, Rect,
    ReportFormat, ReportKind, ResultSource, RevisionId, RevisionState, Sha256Hex, Sheet,
    SheetField, SheetId, SheetKind, Size, SourceRegion, TableClass, TableRef, TemplateRef,
    TextSource, Timestamp, TitleBlock, TitleBlockField, TitleBlockKey, ToleranceModifier, Unit,
    ZoneShape, characteristic_history,
};

fn fresh() -> (Document, FixedEnvironment) {
    let mut env = common::env();
    let doc = Document::new(common::project(&mut env));
    (doc, env)
}

/// Executes `command` and checks the rules every command keeps: command and patch survive
/// JSON, undo restores exactly the project before (typed digits included), redo the project
/// after, and the audit log records the step.
fn run_step(doc: &mut Document, env: &mut FixedEnvironment, command: Command) -> Patch {
    let before = doc.project().clone();
    let before_json = serde_json::to_string(&before).unwrap();
    let json = serde_json::to_string(&command).unwrap();
    assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), command);
    let audit = doc.audit().len();

    let patch = doc.execute(command.clone(), env).unwrap();
    let after = doc.project().clone();
    let patch_json = serde_json::to_string(&patch).unwrap();
    assert_eq!(serde_json::from_str::<Patch>(&patch_json).unwrap(), patch);
    let project_json = serde_json::to_string(&after).unwrap();
    assert_eq!(
        serde_json::from_str::<Project>(&project_json).unwrap(),
        after
    );
    after.check_references().unwrap();
    after.check_measurements().unwrap();
    assert_eq!(doc.audit().len(), audit + 1);
    assert_eq!(doc.audit()[audit].changes, patch.changes);

    doc.undo(env).unwrap();
    assert_eq!(doc.project(), &before, "undo of {json}");
    assert_eq!(serde_json::to_string(doc.project()).unwrap(), before_json);
    doc.redo(env).unwrap();
    assert_eq!(doc.project(), &after, "redo of {json}");
    assert_eq!(serde_json::to_string(doc.project()).unwrap(), project_json);
    patch
}

/// [`run_step`] with the command built first, so it may read the document.
macro_rules! step {
    ($doc:expr, $env:expr, $command:expr $(,)?) => {{
        let command = $command;
        run_step($doc, $env, command)
    }};
}

/// Executes a command that must be refused and checks that nothing changed.
fn refused(doc: &mut Document, env: &mut FixedEnvironment, command: Command) -> CommandError {
    let before = doc.project().clone();
    let audit = doc.audit().len();
    let error = doc.execute(command, env).unwrap_err();
    assert_eq!(doc.project(), &before);
    assert_eq!(doc.audit().len(), audit);
    error
}

fn permille(value: u16) -> Permille {
    Permille::new(value).unwrap()
}

fn region(x: f64) -> OrientedBox {
    OrientedBox {
        center: Point { x, y: 300.0 },
        size: Size {
            width: 40.0,
            height: 8.0,
        },
        angle: 0.0,
    }
}

fn source(sheet: SheetId, x: f64, text: &str) -> SourceRegion {
    SourceRegion {
        sheet,
        region: region(x),
        text_source: TextSource::PdfText,
        raw_text: Some(text.into()),
    }
}

/// A detected proposal on sheet 0 at `x` with job, engines and confidence.
fn proposal(doc: &Document, kind: CharacteristicKind, text: &str, x: f64) -> Proposal {
    let mut p = Proposal::new(
        source(common::sheet(doc.project(), 0), x, text),
        Origin::AutoDetect,
        BalloonPlacement {
            position: Point {
                x: x + 30.0,
                y: 280.0,
            },
            anchor: Point { x, y: 300.0 },
        },
    );
    p.kind = kind;
    p.requirement_text = text.into();
    p.job_id = Some(3);
    p.engines = vec![dimo_core::EngineVersion::new("dimo-detect", "0.2.0")];
    p.confidence = Some(Confidence::new(
        permille(800),
        [FieldConfidence {
            field: ConfidenceField::Nominal,
            value: permille(950),
        }],
    ));
    p
}

fn position_frame() -> GeometricFrame {
    GeometricFrame::single(FrameSegment {
        zone_shape: ZoneShape::Diameter,
        modifiers: vec![ToleranceModifier::MaximumMaterial],
        primary: Some(DatumReference {
            label: "A".into(),
            modifiers: Vec::new(),
        }),
        ..FrameSegment::new(GeometricSymbol::Position, parse_decimal("0.10"))
    })
}

fn pending_ids(doc: &Document) -> Vec<ProposalId> {
    doc.project().proposals.iter().map(|p| p.id).collect()
}

/// Adds a hole, its position frame (child of the hole), a flag note the hole carries, and a
/// basic dimension, as pending proposals.
fn add_four(doc: &mut Document, env: &mut FixedEnvironment) -> Vec<ProposalId> {
    let mut hole = proposal(doc, CharacteristicKind::Diameter, "Ø12 H8", 100.0);
    hole.nominal = parse_decimal("12.0");
    hole.fit = Some("H8".into());
    let mut frame = proposal(doc, CharacteristicKind::Geometric, "pos 0.10 M A", 200.0);
    frame.geometric = Some(position_frame());
    frame.upper_limit = parse_decimal("0.10");
    frame.lower_limit = parse_decimal("0");
    let note = proposal(doc, CharacteristicKind::FlagNote, "1 DEBURR", 300.0);
    let mut basic = proposal(doc, CharacteristicKind::Linear, "[40]", 400.0);
    basic.nominal = parse_decimal("40");
    basic.role = DimensionRole::Basic;
    basic.classification = Classification::Major;
    step!(
        doc,
        env,
        Command::AddProposals {
            proposals: vec![hole, frame, note, basic],
            links: vec![
                ProposalLink {
                    from: 1,
                    to: 0,
                    kind: LinkKind::Parent,
                },
                ProposalLink {
                    from: 0,
                    to: 2,
                    kind: LinkKind::FlagNote,
                },
            ],
        },
    );
    pending_ids(doc)
}

// ---------------------------------------------------------------------------------------------
// Pending proposals

/// ADR 0006, FR-REV-06: storing proposals changes the pending list only. They keep job,
/// engines, confidence and frame, get stable IDs, and batch links name the new IDs.
#[test]
fn proposals_are_stored_without_touching_characteristics() {
    let (mut doc, mut env) = fresh();
    step!(
        &mut doc,
        &mut env,
        common::add_at(doc.project(), 50.0, 50.0, vec![]),
    );
    let before = doc.project().clone();
    let ids = add_four(&mut doc, &mut env);
    let project = doc.project();
    assert_eq!(ids.len(), 4);
    assert_eq!(project.characteristics, before.characteristics);
    assert_eq!(project.balloons, before.balloons);
    assert_eq!(project.numbering, before.numbering);

    let hole = project.proposal(ids[0]).unwrap();
    assert!(!hole.rejected);
    assert_eq!(hole.proposal.job_id, Some(3));
    assert_eq!(hole.proposal.engines[0].name, "dimo-detect");
    assert_eq!(hole.proposal.origin, Origin::AutoDetect);
    let confidence = hole.proposal.confidence.as_ref().unwrap();
    assert_eq!(confidence.overall.get(), 800);
    assert_eq!(
        confidence
            .field(ConfidenceField::Nominal)
            .map(Permille::get),
        Some(950)
    );
    assert_eq!(confidence.field(ConfidenceField::Unit), None);
    assert_eq!(
        hole.proposal.flag_note,
        Some(LinkTarget::Proposal { id: ids[2] })
    );
    let frame = project.proposal(ids[1]).unwrap();
    assert_eq!(
        frame.proposal.parent,
        Some(LinkTarget::Proposal { id: ids[0] })
    );
    assert_eq!(frame.proposal.geometric, Some(position_frame()));
    assert_eq!(
        project.proposal(ids[3]).unwrap().proposal.role,
        DimensionRole::Basic
    );

    // A second batch goes to the end; its proposals may link to what exists already.
    let mut child = proposal(&doc, CharacteristicKind::Depth, "depth 5", 500.0);
    child.parent = Some(LinkTarget::Proposal { id: ids[0] });
    child.flag_note = Some(LinkTarget::Characteristic {
        id: before.characteristics[0].id,
    });
    let patch = step!(
        &mut doc,
        &mut env,
        Command::AddProposals {
            proposals: vec![child],
            links: Vec::new(),
        },
    );
    assert!(matches!(
        patch.changes[..],
        [Change::ProposalInserted { index: 4, .. }]
    ));
    assert_eq!(doc.project().proposals.len(), 5);
    assert_eq!(pending_ids(&doc)[..4], ids[..]);

    // An empty batch is no change and no undo step.
    let patch = doc
        .execute(
            Command::AddProposals {
                proposals: Vec::new(),
                links: Vec::new(),
            },
            &mut env,
        )
        .unwrap();
    assert_eq!(patch.changes.len(), 0);
}

#[test]
fn invalid_proposals_are_refused_as_a_whole() {
    let (mut doc, mut env) = fresh();
    let good = proposal(&doc, CharacteristicKind::Linear, "10", 100.0);
    let add = |proposals: Vec<Proposal>, links: Vec<ProposalLink>| Command::AddProposals {
        proposals,
        links,
    };
    let link = |from, to| ProposalLink {
        from,
        to,
        kind: LinkKind::Parent,
    };
    let unknown_sheet = SheetId::from_uuid(env.new_uuid());
    let unknown_char = CharId::from_uuid(env.new_uuid());
    let unknown_proposal = ProposalId::from_uuid(env.new_uuid());

    let mut off_sheet = good.clone();
    off_sheet.source.sheet = unknown_sheet;
    assert_eq!(
        refused(
            &mut doc,
            &mut env,
            add(vec![good.clone(), off_sheet], vec![])
        ),
        CommandError::UnknownSheet(unknown_sheet)
    );
    let mut zero = good.clone();
    zero.quantity = 0;
    let mut bad_frame = good.clone();
    bad_frame.geometric = Some(GeometricFrame {
        kind: FrameKind::Composite,
        segments: vec![FrameSegment::new(GeometricSymbol::Flatness, None)],
    });
    let mut unsorted = good.clone();
    unsorted.confidence = Some(Confidence {
        overall: permille(1),
        fields: vec![
            FieldConfidence {
                field: ConfidenceField::Unit,
                value: permille(1),
            },
            FieldConfidence {
                field: ConfidenceField::Kind,
                value: permille(1),
            },
        ],
    });
    let mut flat = good.clone();
    flat.source.region.size.width = 0.0;
    for invalid in [zero, bad_frame, unsorted, flat] {
        assert!(matches!(
            refused(&mut doc, &mut env, add(vec![good.clone(), invalid], vec![])),
            CommandError::InvalidProposal(_)
        ));
    }
    for links in [vec![link(0, 0)], vec![link(0, 1)], vec![link(7, 0)]] {
        assert!(matches!(
            refused(&mut doc, &mut env, add(vec![good.clone()], links)),
            CommandError::InvalidLink(_)
        ));
    }
    let mut to_nothing = good.clone();
    to_nothing.parent = Some(LinkTarget::Proposal {
        id: unknown_proposal,
    });
    assert!(matches!(
        refused(&mut doc, &mut env, add(vec![to_nothing], vec![])),
        CommandError::InvalidLink(_)
    ));
    let mut to_no_char = good.clone();
    to_no_char.flag_note = Some(LinkTarget::Characteristic { id: unknown_char });
    assert_eq!(
        refused(&mut doc, &mut env, add(vec![to_no_char], vec![])),
        CommandError::UnknownCharacteristic(unknown_char)
    );
    assert_eq!(doc.project().proposals.len(), 0);

    for command in [
        Command::UpdateProposal {
            id: unknown_proposal,
            values: Vec::new(),
            source: None,
            placement: None,
        },
        Command::AcceptPending {
            ids: vec![unknown_proposal],
            insert_after: None,
        },
        Command::SetProposalsRejected {
            ids: vec![unknown_proposal],
            rejected: true,
        },
        Command::DiscardProposals {
            ids: vec![unknown_proposal],
        },
    ] {
        assert_eq!(
            refused(&mut doc, &mut env, command),
            CommandError::UnknownProposal(unknown_proposal)
        );
    }
}

/// FR-REV-04: a pending proposal is edited field by field with the rules of characteristics,
/// plus its source region and balloon placement.
#[test]
fn a_pending_proposal_is_edited_in_place() {
    let (mut doc, mut env) = fresh();
    let ids = add_four(&mut doc, &mut env);
    let sheet = common::sheet(doc.project(), 0);
    let patch = step!(
        &mut doc,
        &mut env,
        Command::UpdateProposal {
            id: ids[0],
            values: vec![
                FieldValue::RequirementText("Ø12.5 H8".into()),
                FieldValue::Nominal(parse_decimal("12.50").into()),
                FieldValue::Classification(Classification::Critical),
                FieldValue::Role(DimensionRole::Reference),
                FieldValue::Confidence(None),
                FieldValue::FlagNote(None),
            ],
            source: Some(source(sheet, 111.0, "Ø12.5 H8")),
            placement: Some(BalloonPlacement {
                position: Point { x: 1.0, y: 2.0 },
                anchor: Point { x: 3.0, y: 4.0 },
            }),
        },
    );
    assert!(matches!(
        patch.changes[..],
        [Change::ProposalChanged { .. }]
    ));
    let hole = &doc.project().proposal(ids[0]).unwrap().proposal;
    assert_eq!(hole.requirement_text, "Ø12.5 H8");
    assert_eq!(hole.nominal.unwrap().to_string(), "12.50");
    assert_eq!(hole.classification, Classification::Critical);
    assert_eq!(hole.role, DimensionRole::Reference);
    assert_eq!((&hole.confidence, hole.flag_note), (&None, None));
    assert_eq!(hole.source.region.center.x, 111.0);
    assert_eq!(hole.placement.position, Point { x: 1.0, y: 2.0 });
    assert_eq!(pending_ids(&doc), ids, "the list keeps its order");

    // Typed digits count as a change (`12.50` to `12.5`), the same values again do not.
    let digits = Command::UpdateProposal {
        id: ids[0],
        values: vec![FieldValue::Nominal(parse_decimal("12.5").into())],
        source: None,
        placement: None,
    };
    step!(&mut doc, &mut env, digits.clone());
    assert_eq!(doc.execute(digits, &mut env).unwrap().changes.len(), 0);

    // Links of a proposal are set with the batch or by accepting, not by a characteristic
    // field value that names nothing.
    let update = |values| Command::UpdateProposal {
        id: ids[0],
        values,
        source: None,
        placement: None,
    };
    for value in [
        FieldValue::Comment("x".into()),
        FieldValue::Status(CharacteristicStatus::Verified),
        FieldValue::Gauge("caliper".into()),
        FieldValue::RevisionState(RevisionState::Changed),
        FieldValue::Sources(Vec::new()),
    ] {
        assert_eq!(
            refused(&mut doc, &mut env, update(vec![value])),
            CommandError::Field(FieldError::NotOnProposal)
        );
    }
    assert_eq!(
        refused(&mut doc, &mut env, update(vec![FieldValue::Quantity(0)])),
        CommandError::Field(FieldError::ZeroQuantity)
    );
    let mut off_sheet = source(sheet, 1.0, "");
    off_sheet.sheet = SheetId::from_uuid(env.new_uuid());
    assert!(matches!(
        refused(
            &mut doc,
            &mut env,
            Command::UpdateProposal {
                id: ids[0],
                values: Vec::new(),
                source: Some(off_sheet),
                placement: None,
            }
        ),
        CommandError::UnknownSheet(_)
    ));
    assert!(matches!(
        refused(
            &mut doc,
            &mut env,
            Command::UpdateProposal {
                id: ids[0],
                values: Vec::new(),
                source: None,
                placement: Some(BalloonPlacement {
                    position: Point {
                        x: f64::NAN,
                        y: 0.0
                    },
                    anchor: Point { x: 0.0, y: 0.0 },
                }),
            }
        ),
        CommandError::InvalidGeometry(_)
    ));
}

/// FR-REV-01: rejected proposals stay in the project and can come back; discarded ones are
/// gone and links to them are cleared in the same step.
#[test]
fn proposals_are_rejected_put_back_and_discarded() {
    let (mut doc, mut env) = fresh();
    let ids = add_four(&mut doc, &mut env);
    let reject = |ids: Vec<ProposalId>, rejected| Command::SetProposalsRejected { ids, rejected };
    let patch = step!(
        &mut doc,
        &mut env,
        reject(vec![ids[3], ids[1], ids[3]], true),
    );
    assert_eq!(patch.changes.len(), 2);
    let rejected: Vec<bool> = doc.project().proposals.iter().map(|p| p.rejected).collect();
    assert_eq!(rejected, [false, true, false, true]);
    assert_eq!(
        doc.execute(reject(vec![ids[1]], true), &mut env)
            .unwrap()
            .changes
            .len(),
        0
    );
    step!(&mut doc, &mut env, reject(vec![ids[1]], false));
    assert!(!doc.project().proposal(ids[1]).unwrap().rejected);

    // Discarding the hole clears the parent link of its frame; the note goes too.
    let patch = step!(
        &mut doc,
        &mut env,
        Command::DiscardProposals {
            ids: vec![ids[0], ids[2]],
        },
    );
    assert_eq!(pending_ids(&doc), [ids[1], ids[3]]);
    assert_eq!(
        doc.project().proposal(ids[1]).unwrap().proposal.parent,
        None
    );
    assert_eq!(
        patch
            .changes
            .iter()
            .filter(|c| matches!(c, Change::ProposalRemoved { .. }))
            .count(),
        2
    );
    assert_eq!(doc.project().characteristics.len(), 0);
}

/// ADR 0006, FR-REV-01, FR-REV-04, FR-REV-06: accepting pending proposals is one undo step.
/// The characteristics get origin, confidence, frame, role, classification and links; existing
/// characteristics keep everything but their number; what stays pending follows the accepted
/// proposal to its characteristic.
#[test]
fn accepting_pending_proposals_is_one_undo_step() {
    let (mut doc, mut env) = fresh();
    step!(
        &mut doc,
        &mut env,
        common::add_at(
            doc.project(),
            50.0,
            50.0,
            vec![FieldValue::Comment("mine".into())],
        ),
    );
    let ids = add_four(&mut doc, &mut env);
    let existing = doc.project().characteristics[0].clone();

    // The hole and its note, the note second: order of the command is the placement order.
    step!(
        &mut doc,
        &mut env,
        Command::AcceptPending {
            ids: vec![ids[0], ids[2], ids[0]],
            insert_after: None,
        },
    );
    let project = doc.project();
    common::check_invariants(project);
    assert_eq!(project.characteristics[0], existing, "FR-REV-06");
    assert_eq!(pending_ids(&doc), [ids[1], ids[3]]);
    let [hole, note] = [1, 2].map(|i| &project.characteristics[i]);
    assert_eq!(hole.kind, CharacteristicKind::Diameter);
    assert_eq!(hole.origin, Origin::AutoDetect);
    assert_eq!(hole.status, CharacteristicStatus::Accepted);
    assert_eq!(hole.nominal.unwrap().to_string(), "12.0");
    assert_eq!(hole.unit, Some(Unit::Mm), "sheet unit");
    assert_eq!(hole.confidence.as_ref().unwrap().overall.get(), 800);
    assert_eq!(hole.flag_note, Some(note.id));
    assert_eq!(hole.parent, None);
    assert_eq!(hole.sources[0].raw_text.as_deref(), Some("Ø12 H8"));
    assert_eq!(note.kind, CharacteristicKind::FlagNote);
    assert_eq!(
        project
            .flagged_by(note.id)
            .map(|c| c.id)
            .collect::<Vec<_>>(),
        [hole.id]
    );
    let balloon = project.balloons_of(hole.id).next().unwrap();
    assert_eq!(balloon.position, Point { x: 130.0, y: 280.0 });
    // The frame is still pending and now names the characteristic of its parent.
    assert_eq!(
        project.proposal(ids[1]).unwrap().proposal.parent,
        Some(LinkTarget::Characteristic { id: hole.id })
    );
    let hole_id = hole.id;
    let history = characteristic_history(doc.audit(), hole_id);
    assert_eq!(history.last().unwrap().source, ChangeSource::Recognition);

    // The rest, a rejected one included: the frame becomes a child of the hole.
    step!(
        &mut doc,
        &mut env,
        Command::SetProposalsRejected {
            ids: vec![ids[3]],
            rejected: true,
        },
    );
    step!(
        &mut doc,
        &mut env,
        Command::AcceptPending {
            ids: vec![ids[3], ids[1]],
            insert_after: None,
        },
    );
    let project = doc.project();
    common::check_invariants(project);
    assert_eq!(project.proposals.len(), 0);
    assert_eq!(project.characteristics.len(), 5);
    let [basic, frame] = [3, 4].map(|i| &project.characteristics[i]);
    assert_eq!(basic.role, DimensionRole::Basic);
    assert_eq!(basic.classification, Classification::Major);
    assert_eq!(frame.geometric, Some(position_frame()));
    assert_eq!(frame.parent, Some(hole_id));
    assert_eq!(frame.upper_limit.unwrap().to_string(), "0.10");
    assert_eq!(
        project
            .children_of(hole_id)
            .map(|c| c.id)
            .collect::<Vec<_>>(),
        [frame.id]
    );

    // Undo of both accepts and the reject brings all four back, links as they were.
    for _ in 0..3 {
        doc.undo(&mut env).unwrap();
    }
    assert_eq!(pending_ids(&doc), ids);
    assert_eq!(
        doc.project().proposal(ids[1]).unwrap().proposal.parent,
        Some(LinkTarget::Proposal { id: ids[0] })
    );
    assert_eq!(doc.project().characteristics, vec![existing]);
}

/// A link to a proposal that stays pending is dropped on accept; while locked the insert
/// policy numbers the new characteristics; a split callout links to its first characteristic.
#[test]
fn accepting_follows_links_numbering_lock_and_splitting() {
    let (mut doc, mut env) = fresh();
    let ids = add_four(&mut doc, &mut env);
    // The frame alone: its parent is still pending, so it has none.
    step!(
        &mut doc,
        &mut env,
        Command::AcceptPending {
            ids: vec![ids[1]],
            insert_after: None,
        },
    );
    assert_eq!(doc.project().characteristics[0].parent, None);
    assert_eq!(pending_ids(&doc), [ids[0], ids[2], ids[3]]);

    step!(
        &mut doc,
        &mut env,
        Command::LockNumbering {
            reason: LockReason::Manual,
        },
    );
    step!(
        &mut doc,
        &mut env,
        Command::AcceptPending {
            ids: vec![ids[3]],
            insert_after: None,
        },
    );
    common::check_invariants(doc.project());
    assert_eq!(
        common::numbers(doc.project())
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["1", "2"]
    );
    step!(&mut doc, &mut env, Command::UnlockNumbering);

    // With sub-numbers a callout for two features becomes two characteristics; a proposal
    // that named it as parent links to the first.
    step!(
        &mut doc,
        &mut env,
        Command::SetNumberingSettings {
            settings: NumberingSettings {
                multi_instance: MultiInstance::SubNumber,
                ..NumberingSettings::default()
            },
        },
    );
    step!(
        &mut doc,
        &mut env,
        Command::UpdateProposal {
            id: ids[0],
            values: vec![FieldValue::Quantity(2), FieldValue::FlagNote(None)],
            source: None,
            placement: None,
        },
    );
    let mut child = proposal(&doc, CharacteristicKind::Depth, "depth 5", 500.0);
    child.parent = Some(LinkTarget::Proposal { id: ids[0] });
    step!(
        &mut doc,
        &mut env,
        Command::AddProposals {
            proposals: vec![child],
            links: Vec::new(),
        },
    );
    let child_id = *pending_ids(&doc).last().unwrap();
    step!(
        &mut doc,
        &mut env,
        Command::AcceptPending {
            ids: vec![ids[0], child_id],
            insert_after: None,
        },
    );
    let project = doc.project();
    common::check_invariants(project);
    let holes: Vec<_> = project
        .characteristics
        .iter()
        .filter(|c| c.kind == CharacteristicKind::Diameter)
        .collect();
    assert_eq!(holes.len(), 2);
    assert!(holes.iter().all(|c| c.quantity == 1));
    let depth = project
        .characteristics
        .iter()
        .find(|c| c.kind == CharacteristicKind::Depth)
        .unwrap();
    assert_eq!(depth.parent, Some(holes[0].id));
}

// ---------------------------------------------------------------------------------------------
// Characteristic fields

/// The fields of schema 5 are set one by one with `UpdateFields` (MF F4) and show up in the
/// change history (FR-CHR-10).
#[test]
fn new_characteristic_fields_are_field_values() {
    use CharacteristicField as F;
    let (mut doc, mut env) = fresh();
    for x in [50.0, 150.0, 250.0] {
        step!(
            &mut doc,
            &mut env,
            common::add_at(doc.project(), x, 50.0, vec![]),
        );
    }
    let [a, b, c] = [0, 1, 2].map(|i| doc.project().characteristics[i].id);
    let sheet = common::sheet(doc.project(), 1);
    let update = |ids: Vec<CharId>, values| Command::UpdateFields { ids, values };
    let defaults = &doc.project().characteristics[0];
    assert_eq!(defaults.role, DimensionRole::Normal);
    assert_eq!(defaults.revision_state, RevisionState::Unchanged);
    assert_eq!(
        (
            &defaults.geometric,
            defaults.parent,
            defaults.flag_note,
            &defaults.confidence
        ),
        (&None, None, None, &None)
    );

    step!(
        &mut doc,
        &mut env,
        update(
            vec![b],
            vec![
                FieldValue::Kind(CharacteristicKind::Geometric),
                FieldValue::Role(DimensionRole::Reference),
                FieldValue::Geometric(Some(position_frame())),
                FieldValue::Parent(Some(a)),
                FieldValue::FlagNote(Some(c)),
                FieldValue::Confidence(Some(Confidence::new(permille(420), []))),
                FieldValue::RevisionState(RevisionState::Changed),
                FieldValue::Origin(Origin::CarriedOver),
                FieldValue::Sources(vec![source(sheet, 20.0, "moved")]),
            ],
        ),
    );
    let changed = doc.project().characteristic(b).unwrap();
    assert_eq!(changed.role, DimensionRole::Reference);
    assert_eq!(changed.geometric, Some(position_frame()));
    assert_eq!((changed.parent, changed.flag_note), (Some(a), Some(c)));
    assert_eq!(changed.confidence.as_ref().unwrap().overall.get(), 420);
    assert_eq!(changed.revision_state, RevisionState::Changed);
    assert_eq!(changed.origin, Origin::CarriedOver);
    assert_eq!(changed.sources, vec![source(sheet, 20.0, "moved")]);
    let history = characteristic_history(doc.audit(), b);
    let last = history.last().unwrap();
    assert_eq!(last.source, ChangeSource::Manual);
    for field in [
        F::Role,
        F::Geometric,
        F::Parent,
        F::FlagNote,
        F::Confidence,
        F::RevisionState,
    ] {
        assert!(last.fields.contains(&field), "{field:?}");
    }

    // One level of composites, no self links, only existing targets and sheets.
    let unknown = CharId::from_uuid(env.new_uuid());
    for (ids, value) in [
        (vec![c], FieldValue::Parent(Some(b))),
        (vec![a], FieldValue::Parent(Some(c))),
        (vec![a], FieldValue::Parent(Some(a))),
        (vec![a], FieldValue::FlagNote(Some(a))),
    ] {
        assert!(matches!(
            refused(&mut doc, &mut env, update(ids, vec![value])),
            CommandError::InvalidLink(_)
        ));
    }
    assert_eq!(
        refused(
            &mut doc,
            &mut env,
            update(vec![a], vec![FieldValue::FlagNote(Some(unknown))])
        ),
        CommandError::UnknownCharacteristic(unknown)
    );
    let mut off_sheet = source(sheet, 1.0, "");
    off_sheet.sheet = SheetId::from_uuid(env.new_uuid());
    assert!(matches!(
        refused(
            &mut doc,
            &mut env,
            update(vec![a], vec![FieldValue::Sources(vec![off_sheet])])
        ),
        CommandError::UnknownSheet(_)
    ));
    let bad_frame = GeometricFrame {
        kind: FrameKind::Single,
        segments: Vec::new(),
    };
    assert!(matches!(
        refused(
            &mut doc,
            &mut env,
            update(vec![a], vec![FieldValue::Geometric(Some(bad_frame))])
        ),
        CommandError::Field(FieldError::InvalidGeometric(_))
    ));
    let unsorted = Confidence {
        overall: permille(1),
        fields: vec![
            FieldConfidence {
                field: ConfidenceField::Kind,
                value: permille(1),
            };
            2
        ],
    };
    assert_eq!(
        refused(
            &mut doc,
            &mut env,
            update(vec![a], vec![FieldValue::Confidence(Some(unsorted))])
        ),
        CommandError::Field(FieldError::InvalidConfidence)
    );

    // FR-REV-01: the review state has its own command.
    let patch = step!(
        &mut doc,
        &mut env,
        Command::SetStatus {
            ids: vec![a, c, a],
            status: CharacteristicStatus::Verified,
        },
    );
    assert_eq!(patch.changes.len(), 2);
    assert_eq!(
        doc.project().characteristic(a).unwrap().status,
        CharacteristicStatus::Verified
    );
    assert_eq!(
        doc.project().characteristic(b).unwrap().status,
        CharacteristicStatus::Accepted
    );
    let history = characteristic_history(doc.audit(), a);
    assert_eq!(history.last().unwrap().fields, [F::Status]);
    assert_eq!(history.last().unwrap().source, ChangeSource::Manual);
    assert_eq!(
        refused(
            &mut doc,
            &mut env,
            Command::SetStatus {
                ids: vec![unknown],
                status: CharacteristicStatus::Rejected
            }
        ),
        CommandError::UnknownCharacteristic(unknown)
    );

    // Deleting a link target clears the links in the same undo step, also on proposals.
    let mut pending = proposal(&doc, CharacteristicKind::Depth, "depth 5", 400.0);
    pending.parent = Some(LinkTarget::Characteristic { id: a });
    step!(
        &mut doc,
        &mut env,
        Command::AddProposals {
            proposals: vec![pending],
            links: Vec::new(),
        },
    );
    step!(
        &mut doc,
        &mut env,
        Command::DeleteCharacteristics { ids: vec![a, c] },
    );
    let left = doc.project().characteristic(b).unwrap();
    assert_eq!((left.parent, left.flag_note), (None, None));
    assert_eq!(doc.project().proposals[0].proposal.parent, None);
    common::check_invariants(doc.project());
}

#[test]
fn role_follows_the_derivation_hints() {
    use dimo_core::{DerivationHint, DerivationRule, ToleranceDerivation};
    let with = |hints| ToleranceDerivation {
        hints,
        ..ToleranceDerivation::new(DerivationRule::NoToleranceDefined)
    };
    assert_eq!(DimensionRole::of(None), DimensionRole::Normal);
    assert_eq!(
        DimensionRole::of(Some(&with(vec![]))),
        DimensionRole::Normal
    );
    assert_eq!(
        DimensionRole::of(Some(&with(vec![DerivationHint::BasicDimension]))),
        DimensionRole::Basic
    );
    assert_eq!(
        DimensionRole::of(Some(&with(vec![DerivationHint::ReferenceDimension]))),
        DimensionRole::Reference
    );
}

// ---------------------------------------------------------------------------------------------
// Sheets

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        origin: Point { x, y },
        size: Size { width, height },
    }
}

fn field(key: TitleBlockKey, text: &str) -> TitleBlockField {
    TitleBlockField {
        key,
        text: text.into(),
        region: None,
        confidence: None,
    }
}

/// FR-DOC-08: the title block of a sheet is stored as data, set as a whole by layout analysis
/// and corrected field by field. Project settings never change with it (FR-REV-06).
#[test]
fn title_block_is_set_and_corrected() {
    use TitleBlockKey as K;
    let (mut doc, mut env) = fresh();
    let sheet = common::sheet(doc.project(), 0);
    let settings = doc.project().settings.clone();
    let info = doc.project().info.clone();
    let block = TitleBlock {
        region: Some(rect(800.0, 700.0, 380.0, 130.0)),
        fields: vec![
            TitleBlockField {
                region: Some(rect(810.0, 710.0, 100.0, 12.0)),
                confidence: Some(permille(900)),
                ..field(K::PartNumber, "4711")
            },
            field(K::GeneralTolerance, "ISO 2768-mK"),
        ],
    };
    let patch = step!(
        &mut doc,
        &mut env,
        Command::SetTitleBlock {
            sheet,
            title_block: Some(Box::new(block.clone())),
        },
    );
    assert!(matches!(patch.changes[..], [Change::SheetChanged { .. }]));
    assert_eq!(doc.project().sheet(sheet).unwrap().title_block, Some(block));
    assert_eq!(doc.project().settings, settings);
    assert_eq!(doc.project().info, info);

    step!(
        &mut doc,
        &mut env,
        Command::UpdateTitleBlock {
            sheet,
            values: vec![
                field(K::Material, "1.4301"),
                field(K::PartNumber, "4712"),
                field(K::GeneralTolerance, ""),
            ],
        },
    );
    let stored = doc
        .project()
        .sheet(sheet)
        .unwrap()
        .title_block
        .clone()
        .unwrap();
    assert_eq!(stored.region, Some(rect(800.0, 700.0, 380.0, 130.0)));
    assert_eq!(stored.field(K::PartNumber).unwrap().text, "4712");
    assert_eq!(stored.field(K::Material).unwrap().text, "1.4301");
    assert!(stored.field(K::GeneralTolerance).is_none());
    assert_eq!(stored.fields.len(), 2);

    // A sheet without a title block gets one from the first field, and none from an empty one.
    let other = common::sheet(doc.project(), 1);
    let clear = Command::UpdateTitleBlock {
        sheet: other,
        values: vec![field(K::Scale, "")],
    };
    assert_eq!(doc.execute(clear, &mut env).unwrap().changes.len(), 0);
    step!(
        &mut doc,
        &mut env,
        Command::UpdateTitleBlock {
            sheet: other,
            values: vec![field(K::Scale, "1:2")],
        },
    );
    let made = doc
        .project()
        .sheet(other)
        .unwrap()
        .title_block
        .clone()
        .unwrap();
    assert_eq!((made.region, made.fields.len()), (None, 1));
    step!(
        &mut doc,
        &mut env,
        Command::SetTitleBlock {
            sheet: other,
            title_block: None,
        },
    );
    assert_eq!(doc.project().sheet(other).unwrap().title_block, None);

    let twice = TitleBlock {
        region: None,
        fields: vec![field(K::Scale, "1:1"), field(K::Scale, "1:2")],
    };
    let flat = TitleBlock {
        region: Some(rect(0.0, 0.0, 0.0, 5.0)),
        fields: Vec::new(),
    };
    for invalid in [twice, flat] {
        assert!(matches!(
            refused(
                &mut doc,
                &mut env,
                Command::SetTitleBlock {
                    sheet,
                    title_block: Some(Box::new(invalid)),
                }
            ),
            CommandError::InvalidSheetSetting(_)
        ));
    }
    let unknown = SheetId::from_uuid(env.new_uuid());
    assert_eq!(
        refused(
            &mut doc,
            &mut env,
            Command::UpdateTitleBlock {
                sheet: unknown,
                values: Vec::new()
            }
        ),
        CommandError::UnknownSheet(unknown)
    );
}

/// FR-REV-05: regions marked as ignored are kept per sheet and can be taken back; the sheet
/// kind is a field of the sheet (FR-DOC-03).
#[test]
fn ignored_regions_and_sheet_kind() {
    let (mut doc, mut env) = fresh();
    let sheet = common::sheet(doc.project(), 0);
    let ignored = |x: f64, text: &str| IgnoredRegion {
        region: region(x),
        text: text.into(),
    };
    step!(
        &mut doc,
        &mut env,
        Command::IgnoreRegions {
            sheet,
            regions: vec![
                ignored(10.0, "SCALE 1:2"),
                ignored(60.0, ""),
                ignored(10.0, "SCALE 1:2"),
            ],
        },
    );
    assert_eq!(doc.project().sheet(sheet).unwrap().ignored_regions.len(), 2);
    let again = Command::IgnoreRegions {
        sheet,
        regions: vec![ignored(60.0, "")],
    };
    assert_eq!(doc.execute(again, &mut env).unwrap().changes.len(), 0);
    step!(
        &mut doc,
        &mut env,
        Command::UnignoreRegions {
            sheet,
            regions: vec![ignored(10.0, "SCALE 1:2"), ignored(999.0, "not there")],
        },
    );
    assert_eq!(
        doc.project().sheet(sheet).unwrap().ignored_regions,
        vec![ignored(60.0, "")]
    );
    let mut flat = ignored(1.0, "");
    flat.region.size.height = 0.0;
    assert!(matches!(
        refused(
            &mut doc,
            &mut env,
            Command::IgnoreRegions {
                sheet,
                regions: vec![flat]
            }
        ),
        CommandError::InvalidSheetSetting(_)
    ));
    let unknown = SheetId::from_uuid(env.new_uuid());
    for command in [
        Command::IgnoreRegions {
            sheet: unknown,
            regions: Vec::new(),
        },
        Command::UnignoreRegions {
            sheet: unknown,
            regions: Vec::new(),
        },
        Command::SetTitleBlock {
            sheet: unknown,
            title_block: None,
        },
    ] {
        assert_eq!(
            refused(&mut doc, &mut env, command),
            CommandError::UnknownSheet(unknown)
        );
    }

    assert_eq!(
        doc.project().sheet(sheet).unwrap().kind,
        SheetKind::VectorText
    );
    step!(
        &mut doc,
        &mut env,
        Command::UpdateSheet {
            sheet,
            values: vec![SheetField::Kind(SheetKind::VectorOutlined)],
        },
    );
    assert_eq!(
        doc.project().sheet(sheet).unwrap().kind,
        SheetKind::VectorOutlined
    );
}

// ---------------------------------------------------------------------------------------------
// Imported results

/// FR-MEA-04: an import is one undo step, creates its samples, parses values like typed text
/// and records file name and row as the source of each result.
#[test]
fn imported_results_carry_file_and_row() {
    let (mut doc, mut env) = fresh();
    for (x, nominal) in [(50.0, "8"), (150.0, "20")] {
        step!(
            &mut doc,
            &mut env,
            common::add_at(
                doc.project(),
                x,
                50.0,
                vec![
                    FieldValue::Nominal(parse_decimal(nominal).into()),
                    FieldValue::UpperDev(parse_decimal("0.1").into()),
                    FieldValue::LowerDev(parse_decimal("-0.1").into()),
                ],
            ),
        );
    }
    let [a, b] = [0, 1].map(|i| doc.project().characteristics[i].id);
    step!(&mut doc, &mut env, Command::AddSamples { count: 1 });
    let existing = doc.project().samples[0].id;
    step!(
        &mut doc,
        &mut env,
        Command::SetResults {
            results: vec![dimo_core::ResultEntry {
                sample: existing,
                characteristic: a,
                text: "8.05".into(),
                comment: Some("typed".into()),
            }],
        },
    );
    let sample = |serial: &str| ImportedSample {
        serial: serial.into(),
        date: "2026-03-03".into(),
        inspector: "cmm".into(),
        gauges: "CMM 1".into(),
    };
    let value = |sample, characteristic, text: &str, row| ImportedResult {
        sample,
        characteristic,
        text: text.into(),
        row,
    };
    let new = |index| ImportSample::New { index };
    let import = |samples, results| Command::ImportResults {
        file_name: "run 7.csv".into(),
        samples,
        results,
    };
    let patch = step!(
        &mut doc,
        &mut env,
        import(
            vec![sample("SN-7"), sample("SN-8")],
            vec![
                value(ImportSample::Existing { id: existing }, a, "8,01", 2),
                value(new(0), a, "7.990", 3),
                value(new(1), b, "20.2", 5),
                value(new(1), b, "20.3", 6),
            ],
        ),
    );
    assert!(patch.changes.len() >= 5);
    let project = doc.project();
    common::check_invariants(project);
    assert_eq!(project.samples.len(), 3);
    assert_eq!(project.samples[1].serial, "SN-7");
    assert_eq!(project.samples[2].gauges, "CMM 1");
    let cell = |sample, characteristic| dimo_core::ResultCell {
        sample,
        characteristic,
    };
    let replaced = project.result(cell(existing, a)).unwrap();
    assert_eq!(
        replaced.source,
        ResultSource::Import {
            file_name: "run 7.csv".into(),
            row: 2
        }
    );
    assert_eq!(replaced.comment, "typed", "the comment of the cell is kept");
    let typed = project.result(cell(project.samples[1].id, a)).unwrap();
    assert_eq!(serde_json::to_value(typed.value).unwrap()["value"], "7.990");
    let last = project.result(cell(project.samples[2].id, b)).unwrap();
    assert_eq!(
        last.source,
        ResultSource::Import {
            file_name: "run 7.csv".into(),
            row: 6
        }
    );
    assert_eq!(project.results.len(), 3);

    // Typing over an imported value makes it manual again.
    step!(
        &mut doc,
        &mut env,
        Command::SetResults {
            results: vec![dimo_core::ResultEntry {
                sample: existing,
                characteristic: a,
                text: "8.02".into(),
                comment: None,
            }],
        },
    );
    assert_eq!(
        doc.project().result(cell(existing, a)).unwrap().source,
        ResultSource::Manual
    );

    let one = |text: &str, row| vec![value(ImportSample::Existing { id: existing }, a, text, row)];
    for (command, what) in [
        (import(vec![], one("", 2)), "empty value"),
        (import(vec![], one("8", 0)), "row 0"),
        (
            import(vec![], vec![value(new(0), a, "8", 2)]),
            "sample not created",
        ),
        (
            Command::ImportResults {
                file_name: "dir/run.csv".into(),
                samples: vec![],
                results: vec![],
            },
            "directory",
        ),
        (
            Command::ImportResults {
                file_name: String::new(),
                samples: vec![],
                results: vec![],
            },
            "no name",
        ),
    ] {
        assert!(
            matches!(
                refused(&mut doc, &mut env, command),
                CommandError::InvalidImport(_)
            ),
            "{what}"
        );
    }
    assert!(matches!(
        refused(&mut doc, &mut env, import(vec![], one("abc", 2))),
        CommandError::InvalidResult { .. }
    ));
    // A bad value in the last row refuses the whole import, the new sample included.
    refused(
        &mut doc,
        &mut env,
        import(
            vec![sample("SN-9")],
            vec![value(new(0), a, "8", 2), value(new(0), b, "?", 3)],
        ),
    );
    assert!(matches!(
        refused(&mut doc, &mut env, import(vec![sample("SN-7")], vec![])),
        CommandError::Serial(_)
    ));
}

// ---------------------------------------------------------------------------------------------
// Drawing revisions

fn revision(env: &mut FixedEnvironment, label: &str, sheets: u32) -> DrawingRevision {
    let size = Size {
        width: 1190.0,
        height: 842.0,
    };
    DrawingRevision {
        id: RevisionId::from_uuid(env.new_uuid()),
        label: label.into(),
        file_name: format!("part-{label}.pdf"),
        sha256: Sha256Hex::from_bytes(&[9; 32]),
        source: dimo_core::DrawingSource::Pdf,
        imported_at: Timestamp::parse("2026-02-01T00:00:00Z").unwrap(),
        sheets: (0..sheets)
            .map(|index| {
                Sheet::new(
                    SheetId::from_uuid(env.new_uuid()),
                    index,
                    size,
                    SheetKind::VectorText,
                )
            })
            .collect(),
    }
}

/// FR-RVC-01: a project keeps several revisions, one of them current. Adding, switching and
/// removing are commands with inverses.
#[test]
fn revisions_are_added_made_current_and_removed() {
    let (mut doc, mut env) = fresh();
    step!(
        &mut doc,
        &mut env,
        common::add_at(doc.project(), 50.0, 50.0, vec![]),
    );
    let first = doc.project().current_revision;
    let b = revision(&mut env, "B", 2);
    let patch = step!(
        &mut doc,
        &mut env,
        Command::AddRevision {
            revision: Box::new(b.clone()),
            make_current: false,
        },
    );
    assert!(matches!(
        patch.changes[..],
        [Change::RevisionInserted { index: 1, .. }]
    ));
    let project = doc.project();
    assert_eq!(project.current_revision, first);
    assert_eq!(project.revision(b.id), Some(&b));
    assert_eq!(project.revision_of_sheet(b.sheets[1].id).unwrap().id, b.id);
    assert!(!project.is_current_sheet(b.sheets[0].id));
    assert!(project.is_current_sheet(common::sheet(project, 0)));

    let patch = step!(
        &mut doc,
        &mut env,
        Command::SetCurrentRevision { revision: b.id },
    );
    assert!(matches!(
        patch.changes[..],
        [Change::CurrentRevisionChanged { .. }]
    ));
    assert_eq!(doc.project().current_revision().unwrap().id, b.id);
    let same = Command::SetCurrentRevision { revision: b.id };
    assert_eq!(doc.execute(same, &mut env).unwrap().changes.len(), 0);

    let c = revision(&mut env, "C", 1);
    let patch = step!(
        &mut doc,
        &mut env,
        Command::AddRevision {
            revision: Box::new(c.clone()),
            make_current: true,
        },
    );
    assert_eq!(patch.changes.len(), 2);
    assert_eq!(doc.project().current_revision, c.id);

    // In use: current, or balloons, sources, proposals or issued reports on it.
    let remove = |revision| Command::RemoveRevision { revision };
    assert_eq!(
        refused(&mut doc, &mut env, remove(c.id)),
        CommandError::RevisionInUse(c.id)
    );
    assert_eq!(
        refused(&mut doc, &mut env, remove(first)),
        CommandError::RevisionInUse(first),
        "a balloon sits on it"
    );
    let mut pending = Proposal::new(
        source(b.sheets[0].id, 10.0, "x"),
        Origin::AutoDetect,
        BalloonPlacement {
            position: Point { x: 1.0, y: 1.0 },
            anchor: Point { x: 2.0, y: 2.0 },
        },
    );
    pending.requirement_text = "x".into();
    step!(
        &mut doc,
        &mut env,
        Command::AddProposals {
            proposals: vec![pending],
            links: Vec::new(),
        },
    );
    assert_eq!(
        refused(&mut doc, &mut env, remove(b.id)),
        CommandError::RevisionInUse(b.id)
    );
    step!(
        &mut doc,
        &mut env,
        Command::DiscardProposals {
            ids: pending_ids(&doc),
        },
    );
    let patch = step!(&mut doc, &mut env, remove(b.id));
    assert!(matches!(
        patch.changes[..],
        [Change::RevisionRemoved { index: 1, .. }]
    ));
    assert_eq!(doc.project().revisions.len(), 2);

    let unknown = RevisionId::from_uuid(env.new_uuid());
    for command in [
        remove(unknown),
        Command::SetCurrentRevision { revision: unknown },
    ] {
        assert_eq!(
            refused(&mut doc, &mut env, command),
            CommandError::UnknownRevision(unknown)
        );
    }
    let add = |revision: DrawingRevision| Command::AddRevision {
        revision: Box::new(revision),
        make_current: false,
    };
    let good = revision(&mut env, "D", 2);
    let mut same_id = good.clone();
    same_id.id = c.id;
    let mut no_sheets = good.clone();
    no_sheets.sheets.clear();
    let mut used_sheet = good.clone();
    used_sheet.sheets[0].id = c.sheets[0].id;
    let mut twice = good.clone();
    twice.sheets[1].id = twice.sheets[0].id;
    let mut wrong_index = good.clone();
    wrong_index.sheets[1].index = 5;
    let mut flat = good.clone();
    flat.sheets[0].size.width = 0.0;
    let mut padded = good.clone();
    padded.label = " D".into();
    for invalid in [
        same_id,
        no_sheets,
        used_sheet,
        twice,
        wrong_index,
        flat,
        padded,
    ] {
        assert!(matches!(
            refused(&mut doc, &mut env, add(invalid)),
            CommandError::InvalidRevision(_)
        ));
    }

    // An issued report keeps its revision in the project.
    step!(
        &mut doc,
        &mut env,
        Command::RecordIssuedReport {
            kind: ReportKind::InspectionReport,
            template: TemplateRef {
                id: "dimo-default".into(),
                version: 1,
            },
            format: ReportFormat::Pdf,
            output_sha256: Sha256Hex::from_bytes(&[1; 32]),
        },
    );
    step!(&mut doc, &mut env, add(good.clone()));
    step!(
        &mut doc,
        &mut env,
        Command::SetCurrentRevision { revision: good.id },
    );
    assert_eq!(
        refused(&mut doc, &mut env, remove(c.id)),
        CommandError::RevisionInUse(c.id)
    );
}

/// FR-RVC-03: the revision import is one batch and one undo step: the new revision becomes
/// current, balloons of carried over characteristics move to its sheets, and characteristics
/// get their new source, origin and revision state.
#[test]
fn a_revision_import_is_one_undo_step() {
    let (mut doc, mut env) = fresh();
    for x in [50.0, 150.0, 250.0] {
        step!(
            &mut doc,
            &mut env,
            common::add_at(doc.project(), x, 50.0, vec![]),
        );
    }
    let before = doc.project().clone();
    let [kept, changed, removed] = [0, 1, 2].map(|i| before.characteristics[i].id);
    let balloon = |id| before.balloons_of(id).next().unwrap().id;
    let b = revision(&mut env, "B", 1);
    let sheet = b.sheets[0].id;
    let transfer = |id, x: f64| BalloonTransfer {
        id: balloon(id),
        sheet,
        position: Point { x, y: 60.0 },
        anchor: Point {
            x: x - 20.0,
            y: 60.0,
        },
    };
    let carried = |id, x: f64, state| Command::UpdateFields {
        ids: vec![id],
        values: vec![
            FieldValue::Sources(vec![source(sheet, x, "carried")]),
            FieldValue::Origin(Origin::CarriedOver),
            FieldValue::RevisionState(state),
        ],
    };
    let patch = step!(
        &mut doc,
        &mut env,
        Command::Batch {
            commands: vec![
                Command::AddRevision {
                    revision: Box::new(b.clone()),
                    make_current: true,
                },
                Command::TransferBalloons {
                    moves: vec![transfer(kept, 55.0), transfer(changed, 160.0)],
                },
                carried(kept, 55.0, RevisionState::Unchanged),
                carried(changed, 160.0, RevisionState::Changed),
                Command::UpdateFields {
                    ids: vec![removed],
                    values: vec![FieldValue::RevisionState(RevisionState::Removed)],
                },
            ],
        },
    );
    assert!(patch.changes.len() >= 7);
    let project = doc.project();
    common::check_invariants(project);
    assert_eq!(project.current_revision, b.id);
    assert_eq!(
        common::numbers(project),
        common::numbers(&before),
        "numbers stay"
    );
    let moved = project.balloons_of(changed).next().unwrap();
    assert_eq!(
        (moved.sheet, moved.position.x, moved.anchor.x),
        (sheet, 160.0, 140.0)
    );
    assert!(project.is_current_sheet(moved.sheet));
    let state = |id| project.characteristic(id).unwrap().revision_state;
    assert_eq!(
        [kept, changed, removed].map(state),
        [
            RevisionState::Unchanged,
            RevisionState::Changed,
            RevisionState::Removed
        ]
    );
    assert_eq!(
        project.characteristic(kept).unwrap().origin,
        Origin::CarriedOver
    );
    // The removed characteristic stays on the sheet of the old revision.
    let old = project.balloons_of(removed).next().unwrap();
    assert!(!project.is_current_sheet(old.sheet));

    doc.undo(&mut env).unwrap();
    assert_eq!(
        doc.project(),
        &before,
        "one undo takes the whole import back"
    );

    let unknown = SheetId::from_uuid(env.new_uuid());
    let mut off_sheet = transfer(kept, 1.0);
    off_sheet.sheet = unknown;
    assert_eq!(
        refused(
            &mut doc,
            &mut env,
            Command::TransferBalloons {
                moves: vec![off_sheet]
            }
        ),
        CommandError::UnknownSheet(unknown)
    );
    let mut not_finite = transfer(kept, 1.0);
    not_finite.sheet = common::sheet(doc.project(), 1);
    not_finite.anchor.x = f64::INFINITY;
    assert!(matches!(
        refused(
            &mut doc,
            &mut env,
            Command::TransferBalloons {
                moves: vec![not_finite]
            }
        ),
        CommandError::InvalidGeometry(_)
    ));
    // On the same project a transfer to another sheet of the current revision works too.
    let mut to_second = transfer(kept, 5.0);
    to_second.sheet = common::sheet(doc.project(), 1);
    step!(
        &mut doc,
        &mut env,
        Command::TransferBalloons {
            moves: vec![to_second],
        },
    );
}

// ---------------------------------------------------------------------------------------------
// Profiles

fn customer() -> Profile {
    let mut profile = Profile::named("Example customer");
    profile.numbering.multi_instance = MultiInstance::SubNumber;
    profile.numbering.lock_on_issue = false;
    profile.balloon.size_mm = 6.5;
    profile.balloon.leader = false;
    profile.tolerance.default_general = "ISO 2768-mK".into();
    profile.tolerance.decimal_rules = vec![ProfileDecimalRule {
        places: 2,
        tol: parse_decimal("0.05").unwrap(),
    }];
    profile.classification.critical_markers = vec!["CC".into()];
    profile
}

fn table_class(id: &str, class: &str) -> TableClass {
    TableClass {
        table: TableRef {
            id: id.into(),
            version: 1,
        },
        class: class.into(),
    }
}

/// FR-SET-01: applying a profile sets numbering, balloon style, decimal rules and the general
/// tolerances the caller resolved, keeps the profile as the project's snapshot, and is one
/// undo step.
#[test]
fn a_profile_is_applied_and_kept_as_snapshot() {
    let (mut doc, mut env) = fresh();
    step!(
        &mut doc,
        &mut env,
        common::add_at(doc.project(), 50.0, 50.0, vec![FieldValue::Quantity(2)]),
    );
    step!(
        &mut doc,
        &mut env,
        common::add_at(doc.project(), 150.0, 50.0, vec![]),
    );
    assert!(
        doc.project().lock_on_issue(),
        "without a profile issuing locks (D-23)"
    );
    let before = doc.project().settings.clone();
    let profile = customer();
    step!(
        &mut doc,
        &mut env,
        Command::ApplyProfile {
            profile: Box::new(profile.clone()),
            general: Some(table_class("iso-2768-1", "m")),
            general_geometric: Some(table_class("iso-2768-2", "K")),
        },
    );
    let project = doc.project();
    common::check_invariants(project);
    assert_eq!(project.profile.as_ref(), Some(&profile));
    assert!(!project.lock_on_issue());
    let settings = &project.settings;
    assert_eq!(settings.numbering.multi_instance, MultiInstance::SubNumber);
    assert_eq!(settings.balloon_style.size_mm, 6.5);
    assert!(!settings.balloon_style.leader);
    assert_eq!(
        settings.balloon_style.fill_color,
        before.balloon_style.fill_color
    );
    assert_eq!(settings.tolerance.decimal_rules.len(), 1);
    assert_eq!(
        settings.tolerance.decimal_rules[0].tolerance.to_string(),
        "0.05"
    );
    assert_eq!(
        settings.tolerance.general,
        Some(table_class("iso-2768-1", "m"))
    );
    assert_eq!(
        settings.tolerance.general_geometric,
        Some(table_class("iso-2768-2", "K"))
    );
    assert_eq!(
        settings.tolerance.unit_rounding,
        before.tolerance.unit_rounding
    );
    // Numbers follow the new numbering settings (`check_invariants` above, D-22).

    // Without resolved tables the general tolerances stay; clearing keeps the settings.
    let mut other = customer();
    other.profile.name = "Other".into();
    step!(
        &mut doc,
        &mut env,
        Command::ApplyProfile {
            profile: Box::new(other),
            general: None,
            general_geometric: None,
        },
    );
    assert_eq!(
        doc.project().settings.tolerance.general,
        Some(table_class("iso-2768-1", "m"))
    );
    let settings = doc.project().settings.clone();
    let patch = step!(&mut doc, &mut env, Command::ClearProfile);
    assert!(matches!(patch.changes[..], [Change::ProfileChanged { .. }]));
    assert_eq!(doc.project().profile, None);
    assert_eq!(doc.project().settings, settings);
    assert_eq!(
        doc.execute(Command::ClearProfile, &mut env)
            .unwrap()
            .changes
            .len(),
        0
    );

    let apply = |profile: Profile, general| Command::ApplyProfile {
        profile: Box::new(profile),
        general,
        general_geometric: None,
    };
    let mut unnamed = customer();
    unnamed.profile.name = " ".into();
    let mut no_size = customer();
    no_size.balloon.size_mm = 0.0;
    let mut twice = customer();
    twice
        .tolerance
        .decimal_rules
        .push(twice.tolerance.decimal_rules[0]);
    for invalid in [unnamed, no_size, twice] {
        assert!(matches!(
            refused(&mut doc, &mut env, apply(invalid, None)),
            CommandError::InvalidProfile(_)
        ));
    }
    assert!(matches!(
        refused(
            &mut doc,
            &mut env,
            apply(customer(), Some(table_class("No Table", "m")))
        ),
        CommandError::InvalidProjectSetting(_)
    ));
}

/// FR-SET-01, D-23: while the numbering is locked a profile keeps strategy and multi-instance
/// numbering and applies the rest; the preview names what is left out.
#[test]
fn a_profile_leaves_a_locked_numbering_alone() {
    use dimo_core::{InsertPolicy, NumberingStrategy, ProfileSetting, ProfileSkip, SkipReason};
    let (mut doc, mut env) = fresh();
    for x in [50.0, 150.0] {
        step!(
            &mut doc,
            &mut env,
            common::add_at(doc.project(), x, 50.0, vec![]),
        );
    }
    step!(
        &mut doc,
        &mut env,
        Command::LockNumbering {
            reason: LockReason::IssuedReport,
        },
    );
    let numbers: Vec<_> = doc
        .project()
        .characteristics
        .iter()
        .map(|c| c.number)
        .collect();
    let mut profile = customer();
    profile.numbering.strategy = NumberingStrategy::View;
    profile.numbering.insert_when_locked = InsertPolicy::SubNumber;

    let preview = profile.preview(doc.project(), None, None, &[]);
    assert_eq!(preview.characteristics, 2);
    assert!(preview.skipped.contains(&ProfileSkip {
        setting: ProfileSetting::NumberingStrategy,
        reason: SkipReason::NumberingLocked,
    }));
    assert!(preview.skipped.contains(&ProfileSkip {
        setting: ProfileSetting::MultiInstance,
        reason: SkipReason::NumberingLocked,
    }));
    for kept in [
        ProfileSetting::NumberingStrategy,
        ProfileSetting::MultiInstance,
    ] {
        assert!(!preview.changes.contains(&kept), "{kept:?}");
    }
    for changed in [
        ProfileSetting::InsertWhenLocked,
        ProfileSetting::LockOnIssue,
        ProfileSetting::BalloonSize,
        ProfileSetting::BalloonLeader,
        ProfileSetting::DecimalRules,
        ProfileSetting::CriticalMarkers,
    ] {
        assert!(preview.changes.contains(&changed), "{changed:?}");
    }

    let before = doc.project().settings.numbering;
    step!(
        &mut doc,
        &mut env,
        Command::ApplyProfile {
            profile: Box::new(profile.clone()),
            general: None,
            general_geometric: None,
        },
    );
    let project = doc.project();
    assert_eq!(project.settings.numbering.strategy, before.strategy);
    assert_eq!(
        project.settings.numbering.multi_instance,
        before.multi_instance
    );
    assert_eq!(
        project.settings.numbering.insert_when_locked,
        InsertPolicy::SubNumber
    );
    assert_eq!(project.settings.balloon_style.size_mm, 6.5);
    assert_eq!(project.profile.as_ref(), Some(&profile));
    assert_eq!(
        project
            .characteristics
            .iter()
            .map(|c| c.number)
            .collect::<Vec<_>>(),
        numbers
    );
    // Applied once, nothing is left to change except what the profile never sets.
    let again = profile.preview(project, None, None, &[]);
    assert!(again.changes.is_empty(), "{:?}", again.changes);
}

/// FR-SET-01: "save current settings as a profile" makes a profile that gives the same
/// settings back when applied.
#[test]
fn a_profile_made_from_a_project_applies_to_the_same_settings() {
    let (mut doc, mut env) = fresh();
    step!(
        &mut doc,
        &mut env,
        Command::ApplyProfile {
            profile: Box::new(customer()),
            general: None,
            general_geometric: None,
        },
    );
    let made = Profile::from_project(doc.project(), " Copy ", "ISO 2768-m");
    assert_eq!(made.validate(), Ok(()));
    assert_eq!(made.profile.name, "Copy");
    assert_eq!(made.tolerance.default_general, "ISO 2768-m");
    // The snapshot's markers carry over; lock_on_issue follows it too.
    assert_eq!(made.classification, customer().classification);
    assert!(!made.numbering.lock_on_issue);
    let mut copy = customer();
    copy.profile.name = "Copy".into();
    copy.tolerance.default_general = "ISO 2768-m".into();
    assert_eq!(made, copy);

    let (other, _env) = fresh();
    assert!(
        made.preview(other.project(), None, None, &[])
            .changes
            .contains(&dimo_core::ProfileSetting::BalloonSize)
    );
    let plain = Profile::from_project(other.project(), "Plain", "");
    assert_eq!(plain.numbering, dimo_core::ProfileNumbering::default());
    assert_eq!(plain.classification.critical_markers, Vec::<String>::new());
}

/// The preview of an unlocked project lists changes only, and carries the parts the caller
/// could not resolve.
#[test]
fn a_profile_preview_lists_changes_and_unresolved_parts() {
    use dimo_core::{ProfileSetting, ProfileSkip, SkipReason};
    let (doc, _env) = fresh();
    let profile = customer();
    let unresolved = [ProfileSkip {
        setting: ProfileSetting::GeneralGeometric,
        reason: SkipReason::TableUnavailable,
    }];
    let preview = profile.preview(
        doc.project(),
        Some(&table_class("iso-2768-1", "m")),
        None,
        &unresolved,
    );
    assert_eq!(preview.skipped, unresolved);
    assert!(preview.changes.contains(&ProfileSetting::GeneralTolerance));
    assert!(!preview.changes.contains(&ProfileSetting::GeneralGeometric));
    assert!(preview.changes.contains(&ProfileSetting::MultiInstance));
    assert!(!preview.changes.contains(&ProfileSetting::NumberingStrategy));
    // The fresh project issues with a lock; the customer profile says it must not.
    assert!(preview.changes.contains(&ProfileSetting::LockOnIssue));
}

/// The general geometric tolerance is a tolerance setting of its own (FR-GDT-03).
#[test]
fn general_geometric_tolerance_is_a_setting() {
    use dimo_core::ToleranceField;
    let (mut doc, mut env) = fresh();
    assert_eq!(doc.project().settings.tolerance.general_geometric, None);
    step!(
        &mut doc,
        &mut env,
        Command::UpdateToleranceSettings {
            values: vec![ToleranceField::GeneralGeometric(Some(table_class(
                "iso-2768-2",
                "K",
            )))],
        },
    );
    assert_eq!(
        doc.project().settings.tolerance.general_geometric,
        Some(table_class("iso-2768-2", "K"))
    );
    assert!(matches!(
        refused(
            &mut doc,
            &mut env,
            Command::UpdateToleranceSettings {
                values: vec![ToleranceField::GeneralGeometric(Some(table_class("x", "")))],
            }
        ),
        CommandError::InvalidProjectSetting(_)
    ));
}

/// The workpiece thickness is one tolerance setting of the project (FR-TOL-05), and a
/// derivation can say that its limits are a general geometric tolerance (FR-TOL-03).
#[test]
fn thickness_and_geometric_derivation() {
    use dimo_core::{
        DerivationRule, GeometricDerivation, GeometricLength, Length, SizeRange, TableLookup,
        ToleranceDerivation, ToleranceField,
    };
    let (mut doc, mut env) = fresh();
    assert_eq!(doc.project().settings.tolerance.thickness, None);
    let thickness = |text: &str, unit| {
        Some(Length {
            value: parse_decimal(text).unwrap(),
            unit,
        })
    };
    let set = |value| Command::UpdateToleranceSettings {
        values: vec![ToleranceField::Thickness(value)],
    };
    step!(&mut doc, &mut env, set(thickness("12.50", Unit::Mm)));
    let stored = doc.project().settings.tolerance.thickness.unwrap();
    assert_eq!(
        (stored.value.to_string().as_str(), stored.unit),
        ("12.50", Unit::Mm)
    );
    step!(&mut doc, &mut env, set(thickness("0.5", Unit::In)));
    for invalid in [
        thickness("0", Unit::Mm),
        thickness("-2", Unit::Mm),
        thickness("5", Unit::Deg),
    ] {
        assert!(matches!(
            refused(&mut doc, &mut env, set(invalid)),
            CommandError::InvalidProjectSetting(_)
        ));
    }
    step!(&mut doc, &mut env, set(None));
    assert_eq!(doc.project().settings.tolerance.thickness, None);

    step!(
        &mut doc,
        &mut env,
        common::add_at(doc.project(), 50.0, 50.0, vec![])
    );
    let id = doc.project().characteristics[0].id;
    let derivation = ToleranceDerivation {
        draft: true,
        geometric: Some(GeometricDerivation {
            symbol: GeometricSymbol::Perpendicularity,
            length_of: GeometricLength::ShorterSide,
            length: parse_decimal("80"),
            zone: parse_decimal("0.4").unwrap(),
        }),
        ..ToleranceDerivation::new(DerivationRule::General {
            lookup: TableLookup {
                table: TableRef {
                    id: "iso-2768-2".into(),
                    version: 1,
                },
                part: "perpendicularity".into(),
                class: "K".into(),
                range: SizeRange {
                    min: None,
                    max: None,
                },
            },
        })
    };
    step!(
        &mut doc,
        &mut env,
        Command::UpdateFields {
            ids: vec![id],
            values: vec![
                FieldValue::Kind(CharacteristicKind::Geometric),
                FieldValue::UpperLimit(parse_decimal("0.4").into()),
                FieldValue::LowerLimit(parse_decimal("0").into()),
                FieldValue::Derivation(Some(derivation.clone())),
            ],
        },
    );
    assert_eq!(
        doc.project().characteristic(id).unwrap().derivation,
        Some(derivation)
    );
}
