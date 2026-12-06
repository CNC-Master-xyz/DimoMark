//! The revision plan on text runs alone (A.20, FR-RVC-01 to FR-RVC-03), so it needs no PDFium:
//! one old sheet paired twice, an unpaired old sheet, and a changed callout that keeps its status
//! and values until the user accepts the change. The synthetic drawings of the whole flow are in
//! `dimo-cli/tests/revision.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::cast_precision_loss,
    reason = "helpers and measurements of a test crate; rust.md allows unwrap in tests"
)]

use dimo_core::characteristic::{CharacteristicStatus, Origin, RevisionState};
use dimo_core::geometry::{OrientedBox, Point, Rect, Size};
use dimo_core::sheet::{DrawingRevision, Sheet, SheetKind};
use dimo_core::{
    Balloon, BalloonId, BalloonStyleOverride, CharId, Characteristic, DisplayNumber, Document,
    Environment as _, FixedEnvironment, Project, ProjectInfo, RevisionId, Sha256Hex, SheetId,
    SourceRegion, TextSource,
};
use dimo_detect::CalloutOnly;
use dimo_detect::revision::{
    CarryOutcome, PlanInput, RevisionPlan, SheetText, duplicate_pairing, import_command,
    pair_sheets, plan_revision,
};
use dimo_pdf::{RegionRun, TextRun};
use rust_decimal::Decimal;

const SIZE: Size = Size {
    width: 842.0,
    height: 595.0,
};

fn revision(env: &mut FixedEnvironment, name: &str, sheets: u32) -> DrawingRevision {
    DrawingRevision {
        id: RevisionId::from_uuid(env.new_uuid()),
        label: String::new(),
        file_name: name.into(),
        sha256: Sha256Hex::of(name.as_bytes()),
        source: dimo_core::DrawingSource::Pdf,
        imported_at: env.now(),
        sheets: (0..sheets)
            .map(|i| {
                Sheet::new(
                    SheetId::from_uuid(env.new_uuid()),
                    i,
                    SIZE,
                    SheetKind::VectorText,
                )
            })
            .collect(),
    }
}

fn run(text: &str, x: f64, y: f64) -> RegionRun {
    let bbox = Rect::new(x, y, 6.0 * text.chars().count() as f64, 10.0);
    RegionRun {
        run: TextRun {
            text: text.to_owned(),
            bbox,
            rotation: 0.0,
            font_name: "Helvetica".into(),
            font_size: 10.0,
        },
        frame: OrientedBox {
            center: bbox.center(),
            size: bbox.size,
            angle: 0.0,
        },
        framed: false,
    }
}

/// The two callouts both sheets of a test have, unless a test changes one.
fn callouts() -> Vec<RegionRun> {
    vec![run("10.5", 100.0, 100.0), run("20.5", 300.0, 100.0)]
}

fn text(runs: Vec<RegionRun>) -> SheetText {
    SheetText { size: SIZE, runs }
}

/// A characteristic with the callout `text` at (`x`, `y`) of `sheet` and a balloon beside it.
fn add_callout(
    env: &mut FixedEnvironment,
    project: &mut Project,
    sheet: SheetId,
    number: u32,
    callout: &str,
    x: f64,
    y: f64,
) -> CharId {
    let r = run(callout, x, y);
    let mut c = Characteristic::manual(
        CharId::from_uuid(env.new_uuid()),
        DisplayNumber::plain(number),
    );
    callout.clone_into(&mut c.requirement_text);
    c.nominal = callout.parse::<Decimal>().ok();
    c.sources = vec![SourceRegion {
        sheet,
        region: OrientedBox {
            size: Size {
                width: r.frame.size.width + 2.0,
                height: r.frame.size.height + 2.0,
            },
            ..r.frame
        },
        text_source: TextSource::PdfText,
        raw_text: Some(callout.to_owned()),
    }];
    let id = c.id;
    project.balloons.push(Balloon {
        id: BalloonId::from_uuid(env.new_uuid()),
        characteristic: id,
        sheet,
        position: Point { x, y: y - 30.0 },
        anchor: Point { x, y },
        style: BalloonStyleOverride::default(),
    });
    project.characteristics.push(c);
    id
}

fn plan_of(
    project: &Project,
    new: &DrawingRevision,
    old_text: &[SheetText],
    new_text: &[SheetText],
    pairing: Option<&[Option<u32>]>,
) -> RevisionPlan {
    let old = project.current_revision().unwrap();
    let pairs = pair_sheets(old, old_text, new, new_text, pairing);
    plan_revision(
        &PlanInput {
            project,
            revision: new,
            old_text,
            new_text,
            interpreter: &CalloutOnly,
            job_id: None,
        },
        pairs,
        &[],
    )
}

fn imported(
    project: Project,
    plan: &RevisionPlan,
    new: &DrawingRevision,
    env: &mut FixedEnvironment,
) -> Project {
    let command = import_command(&project, plan, new.clone());
    let mut doc = Document::new(project);
    doc.execute(command, env).unwrap();
    doc.into_project()
}

/// Regression (A.20 review): two new sheets paired with the same old sheet overwrote each other,
/// so the characteristics went to the last new sheet and the new text of the first sheet was
/// read against the runs of the other. An old sheet is paired once: the first new sheet keeps
/// it, the others have no counterpart.
#[test]
fn an_old_sheet_is_paired_at_most_once() {
    let mut env = FixedEnvironment::new();
    let a = revision(&mut env, "a.pdf", 1);
    let b = revision(&mut env, "b.pdf", 2);
    let mut project = Project::new(ProjectInfo::default(), a.clone());
    let first = add_callout(
        &mut env,
        &mut project,
        a.sheets[0].id,
        1,
        "10.5",
        100.0,
        100.0,
    );
    let second = add_callout(
        &mut env,
        &mut project,
        a.sheets[0].id,
        2,
        "20.5",
        300.0,
        100.0,
    );
    let old_text = vec![text(callouts())];
    // The second new sheet has an extra dimension; the first sheet is the same as the old one.
    let mut more = callouts();
    more.push(run("33.3", 500.0, 300.0));
    let new_text = vec![text(callouts()), text(more)];

    assert_eq!(duplicate_pairing(&[Some(0), Some(0)]), Some(0));
    assert_eq!(duplicate_pairing(&[Some(1), None, Some(1)]), Some(1));
    assert_eq!(duplicate_pairing(&[Some(0), None, Some(1)]), None);

    let plan = plan_of(
        &project,
        &b,
        &old_text,
        &new_text,
        Some(&[Some(0), Some(0)]),
    );
    assert_eq!(plan.pairs[0].old_sheet, Some(a.sheets[0].id));
    assert_eq!(plan.pairs[1].old_sheet, None);
    assert_eq!(plan.counts.unchanged, 2);
    assert_eq!(plan.counts.removed, 0);
    for item in &plan.carried {
        assert_eq!(item.sheet, b.sheets[0].id, "{}", item.number);
        assert!(item.balloons.iter().all(|t| t.sheet == b.sheets[0].id));
        assert!(item.sources.iter().all(|s| s.sheet == b.sheets[0].id));
    }
    // The unpaired second sheet is all new: its three dimensions are proposed there, none on the
    // first sheet.
    assert_eq!(plan.new.len(), 3);
    assert!(plan.new.iter().all(|p| p.source.sheet == b.sheets[1].id));

    let project = imported(project, &plan, &b, &mut env);
    for id in [first, second] {
        assert!(
            project
                .balloons_of(id)
                .all(|balloon| balloon.sheet == b.sheets[0].id)
        );
    }
}

/// An old sheet without a counterpart: everything on it is removed, kept with its number, status
/// and values, its balloon stays on the old sheet and the item is marked, not deleted.
#[test]
fn characteristics_of_an_unpaired_sheet_become_removed() {
    let mut env = FixedEnvironment::new();
    let a = revision(&mut env, "a.pdf", 2);
    let b = revision(&mut env, "b.pdf", 1);
    let mut project = Project::new(ProjectInfo::default(), a.clone());
    let kept = add_callout(
        &mut env,
        &mut project,
        a.sheets[0].id,
        1,
        "10.5",
        100.0,
        100.0,
    );
    let lost = add_callout(
        &mut env,
        &mut project,
        a.sheets[1].id,
        2,
        "20.5",
        300.0,
        100.0,
    );
    let old_text = vec![
        text(vec![run("10.5", 100.0, 100.0)]),
        text(vec![run("20.5", 300.0, 100.0)]),
    ];
    let new_text = vec![text(vec![run("10.5", 100.0, 100.0)])];

    let plan = plan_of(&project, &b, &old_text, &new_text, None);
    assert_eq!(plan.counts.unchanged, 1);
    assert_eq!(plan.counts.removed, 1);
    assert_eq!(plan.removed.len(), 1);
    assert_eq!(plan.removed[0].id, lost);
    assert_eq!(plan.removed[0].number, "2");
    assert_eq!(plan.removed[0].old_text.as_deref(), Some("20.5"));
    assert_eq!(plan.carried.len(), 1);
    assert_eq!(plan.carried[0].id, kept);
    assert_eq!(plan.carried[0].outcome, CarryOutcome::Unchanged);
    assert_eq!(plan.counts.new, 0);

    let project = imported(project, &plan, &b, &mut env);
    let lost = project.characteristic(lost).unwrap();
    assert_eq!(lost.revision_state, RevisionState::Removed);
    assert_eq!(lost.number, DisplayNumber::plain(2));
    assert_eq!(lost.status, CharacteristicStatus::Accepted);
    assert_eq!(lost.nominal, Some(Decimal::new(205, 1)));
    let kept = project.characteristic(kept).unwrap();
    assert_eq!(kept.revision_state, RevisionState::Unchanged);
    assert_eq!(kept.origin, Origin::CarriedOver);
}

/// A changed callout keeps its status and its values until the user accepts the change: the
/// import only moves the source to the new text and marks the item `changed` (FR-RVC-03).
#[test]
fn a_changed_characteristic_keeps_status_and_values_until_resolved() {
    let mut env = FixedEnvironment::new();
    let a = revision(&mut env, "a.pdf", 1);
    let b = revision(&mut env, "b.pdf", 1);
    let mut project = Project::new(ProjectInfo::default(), a.clone());
    let id = add_callout(
        &mut env,
        &mut project,
        a.sheets[0].id,
        1,
        "10.5",
        100.0,
        100.0,
    );
    project.characteristics[0].status = CharacteristicStatus::Verified;
    let old_text = vec![text(callouts()[..1].to_vec())];
    let new_text = vec![text(vec![run("12.5", 100.0, 100.0)])];

    let plan = plan_of(&project, &b, &old_text, &new_text, None);
    assert_eq!(plan.counts.changed, 1);
    assert_eq!(plan.counts.removed, 0);
    assert_eq!(plan.carried[0].outcome, CarryOutcome::Changed);
    assert_eq!(plan.carried[0].old_text.as_deref(), Some("10.5"));
    assert_eq!(plan.carried[0].new_text.as_deref(), Some("12.5"));
    // The new text belongs to the characteristic, it is not proposed again.
    assert_eq!(plan.counts.new, 0);

    let project = imported(project, &plan, &b, &mut env);
    let c = project.characteristic(id).unwrap();
    assert_eq!(c.revision_state, RevisionState::Changed);
    assert_eq!(c.status, CharacteristicStatus::Verified);
    assert_eq!(c.requirement_text, "10.5");
    assert_eq!(c.nominal, Some(Decimal::new(105, 1)));
    assert_eq!(c.number, DisplayNumber::plain(1));
    assert_eq!(c.sources[0].sheet, b.sheets[0].id);
    assert_eq!(c.sources[0].raw_text.as_deref(), Some("12.5"));
}
