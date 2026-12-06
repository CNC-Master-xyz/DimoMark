//! Revision import end to end on synthetic drawings (A.20, FR-RVC-01 to FR-RVC-03): revision A
//! is ballooned by box select on its truth regions, revision B of the same seed (one changed
//! value, one removed dimension, a moved view, one added dimension) is compared and imported.
//! Here and not in `dimo-detect`, because only `dimo-cli` may depend on the generator
//! (rust.md dependency direction).
//!
//! Skips without PDFium like the `dimo-pdf` tests, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(
    clippy::unwrap_used,
    clippy::print_stderr,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    reason = "helpers and measurements of a test crate; rust.md allows unwrap in tests"
)]

use std::collections::BTreeMap;
use std::time::Instant;

use dimo_core::characteristic::{CharacteristicStatus, Origin, RevisionState};
use dimo_core::geometry::{OrientedBox, Point, Rect, Size};
use dimo_core::proposal::{BalloonPlacement, Proposal};
use dimo_core::{CharId, Command, Environment as _, FixedEnvironment, Language, Project};
use dimo_detect::revision::{
    CarryOutcome, PlanInput, SheetText, import_command, pair_sheets, plan_revision, raster_regions,
    sheet_text,
};
use dimo_detect::{BoxSelectContext, CalloutOnly, box_select};
use dimo_export::{BalloonMode, ExportFormat, RenderOptions};
use dimo_io::lock::LockOwner;
use dimo_io::project::{
    Layout, NewProject, ProjectSession, create_from_drawing, open_drawing, read_drawing,
};
use dimo_pdf::compare::DiffOptions;
use dimo_pdf::{PdfEngine, PdfError, RasterSource};

fn pdfium_required() -> bool {
    std::env::var("CI").is_ok_and(|v| v == "true")
        || std::env::var("DIMO_REQUIRE_PDFIUM").is_ok_and(|v| !v.is_empty() && v != "0")
}

fn engine() -> Option<PdfEngine> {
    match PdfEngine::start() {
        Ok(engine) => Some(engine),
        Err(e @ PdfError::LibraryNotFound { .. }) if !pdfium_required() => {
            eprintln!("SKIPPED (PDFium missing): {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn grown(r: &OrientedBox, margin: f64) -> OrientedBox {
    OrientedBox {
        size: Size {
            width: r.size.width + 2.0 * margin,
            height: r.size.height + 2.0 * margin,
        },
        ..*r
    }
}

fn owner() -> LockOwner {
    LockOwner {
        user: "test".into(),
        pid: 1,
        since: FixedEnvironment::new().now(),
    }
}

/// Revision A ballooned by box select on every truth region grown by `margin`: characteristic
/// `i` is truth `i`.
fn ballooned(
    engine: &PdfEngine,
    env: &mut FixedEnvironment,
    margin: f64,
) -> (ProjectSession, Vec<String>) {
    let a = dimo_synth::generate(5, 12).unwrap();
    let created =
        create_from_drawing(a.pdf, "synth_5.pdf", engine, NewProject::default(), env).unwrap();
    let mut session = created.session;
    let sheet = session.project().revisions[0].sheets[0].id;
    let mut ids = Vec::new();
    for truth in &a.truth.characteristics {
        let region = grown(&truth.region, margin);
        let text = created.source.region_text(0, region).unwrap();
        let placement = BalloonPlacement {
            position: Point {
                x: region.center.x + 30.0,
                y: region.center.y - 20.0,
            },
            anchor: region.center,
        };
        let proposals: Vec<Proposal> = box_select(
            sheet,
            &region,
            &text,
            &BoxSelectContext {
                interpreter: &CalloutOnly,
                drawing_unit: dimo_core::Unit::Mm,
                placement,
                job_id: None,
                thickness: None,
                critical_markers: &[],
            },
        );
        assert_eq!(proposals.len(), 1, "{}", truth.id);
        session
            .execute(
                Command::AcceptProposals {
                    proposals,
                    insert_after: None,
                },
                env,
            )
            .unwrap();
        ids.push(truth.id.clone());
    }
    (session, ids)
}

fn texts(source: &dyn RasterSource) -> Vec<SheetText> {
    (0..source.sheet_count())
        .map(|s| sheet_text(source, s).unwrap())
        .collect()
}

fn normalized(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Regression (A.20, found in the real app): a box drawn loosely around a callout also holds the
/// callout of the moved view, which was taken as unchanged, so its balloon stayed behind.
#[test]
fn loose_boxes_still_find_moved_dimensions() {
    let Some(engine) = engine() else {
        return;
    };
    let mut env = FixedEnvironment::new();
    let (session, truth_ids) = ballooned(&engine, &mut env, 4.5);
    let before = session.project().clone();
    let (b, edits) = dimo_synth::generate_revision(5, 12).unwrap();
    let (drawing, opened) = read_drawing(b.pdf, "synth_5_b.pdf", &engine, &mut env).unwrap();
    let old = open_drawing(&session, &engine).unwrap();
    let old_text = texts(old.source.as_ref());
    let new_text = texts(opened.source.as_ref());
    let pairs = pair_sheets(
        before.current_revision().unwrap(),
        &old_text,
        &drawing.revision,
        &new_text,
        None,
    );
    let raster = raster_regions(
        old.source.as_ref(),
        opened.source.as_ref(),
        &pairs,
        &DiffOptions::default(),
    )
    .unwrap();
    let plan = plan_revision(
        &PlanInput {
            project: &before,
            revision: &drawing.revision,
            old_text: &old_text,
            new_text: &new_text,
            interpreter: &CalloutOnly,
            job_id: None,
        },
        pairs,
        &raster,
    );
    for (c, id) in before.characteristics.iter().zip(&truth_ids) {
        let outcome = plan
            .carried
            .iter()
            .find(|x| x.id == c.id)
            .map(|x| x.outcome);
        if edits.moved.contains(id) {
            assert_eq!(outcome, Some(CarryOutcome::Moved), "{id}");
        } else if !edits.changed.contains(id) && !edits.removed.contains(id) {
            assert_eq!(outcome, Some(CarryOutcome::Unchanged), "{id}");
        }
    }
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one walk through import, undo, save and export"
)]
fn revision_b_is_compared_imported_undone_saved_and_exported() {
    let Some(engine) = engine() else {
        return;
    };
    let mut env = FixedEnvironment::new();
    let (mut session, truth_ids) = ballooned(&engine, &mut env, 1.5);
    let before = session.project().clone();
    let truth_of: BTreeMap<CharId, String> = before
        .characteristics
        .iter()
        .map(|c| c.id)
        .zip(truth_ids.iter().cloned())
        .collect();

    let (b, edits) = dimo_synth::generate_revision(5, 12).unwrap();
    let (mut drawing, opened) =
        read_drawing(b.pdf.clone(), "synth_5_b.pdf", &engine, &mut env).unwrap();
    drawing.revision.label = "B".into();
    let old = open_drawing(&session, &engine).unwrap();

    let started = Instant::now();
    let old_text = texts(old.source.as_ref());
    let new_text = texts(opened.source.as_ref());
    let old_revision = before.current_revision().unwrap();
    let pairs = pair_sheets(old_revision, &old_text, &drawing.revision, &new_text, None);
    assert_eq!(pairs.len(), 1);
    assert!(pairs[0].size_match);
    assert_eq!(
        pairs[0].alignment.method,
        dimo_detect::revision::AlignmentMethod::Identity,
        "{:?}",
        pairs[0].alignment
    );
    let raster = raster_regions(
        old.source.as_ref(),
        opened.source.as_ref(),
        &pairs,
        &DiffOptions::default(),
    )
    .unwrap();
    assert!(!raster[0].is_empty(), "the edits change the ink");
    let plan = plan_revision(
        &PlanInput {
            project: &before,
            revision: &drawing.revision,
            old_text: &old_text,
            new_text: &new_text,
            interpreter: &CalloutOnly,
            job_id: Some(7),
        },
        pairs,
        &raster,
    );
    eprintln!(
        "plan of {} characteristics in {} ms: {:?}",
        before.characteristics.len(),
        started.elapsed().as_millis(),
        plan.counts
    );

    // Each carry over case.
    let outcome: BTreeMap<String, CarryOutcome> = plan
        .carried
        .iter()
        .map(|c| (truth_of[&c.id].clone(), c.outcome))
        .collect();
    for id in &truth_ids {
        let want = if edits.changed.contains(id) {
            Some(CarryOutcome::Changed)
        } else if edits.removed.contains(id) {
            None
        } else if edits.moved.contains(id) {
            Some(CarryOutcome::Moved)
        } else {
            Some(CarryOutcome::Unchanged)
        };
        assert_eq!(outcome.get(id).copied(), want, "{id}");
    }
    let removed: Vec<&str> = plan
        .removed
        .iter()
        .map(|r| truth_of[&r.id].as_str())
        .collect();
    assert_eq!(removed, edits.removed);
    let changed = plan
        .carried
        .iter()
        .find(|c| c.outcome == CarryOutcome::Changed)
        .unwrap();
    let new_truth = |id: &str| {
        b.truth
            .characteristics
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .clone()
    };
    assert_eq!(
        normalized(changed.new_text.as_deref().unwrap()),
        normalized(&new_truth(&edits.changed[0]).requirement_text)
    );
    assert_eq!(plan.new.len(), 1, "{:?}", plan.new);
    assert_eq!(
        normalized(&plan.new[0].requirement_text),
        normalized(&new_truth(&edits.added[0]).requirement_text)
    );
    // A moved balloon follows the view.
    let moved = plan
        .carried
        .iter()
        .find(|c| c.outcome == CarryOutcome::Moved)
        .unwrap();
    let old_balloon = before.balloons_of(moved.id).next().unwrap();
    let (dx, dy) = dimo_synth::REVISION_SHIFT;
    assert!((moved.balloons[0].position.x - old_balloon.position.x - dx).abs() < 1.0);
    assert!((moved.balloons[0].position.y - old_balloon.position.y - dy).abs() < 1.0);
    // The changed callout lies in a changed region.
    let inside = |r: &Rect, p: Point| {
        p.x >= r.origin.x
            && p.x <= r.origin.x + r.size.width
            && p.y >= r.origin.y
            && p.y <= r.origin.y + r.size.height
    };
    let changed_at = new_truth(&edits.changed[0]).region.center;
    assert!(
        plan.pairs[0]
            .changed_regions
            .iter()
            .any(|r| inside(r, changed_at))
    );

    // Import as one undo step.
    let command = import_command(&before, &plan, drawing.revision.clone());
    assert!(
        session.execute(command.clone(), &mut env).is_err(),
        "refused without the drawing file"
    );
    session.insert_drawing(drawing.bytes.clone());
    session.execute(command, &mut env).unwrap();
    let after = session.project().clone();
    assert_eq!(after.current_revision, drawing.revision.id);
    let numbers = |p: &Project| -> Vec<String> {
        p.characteristics
            .iter()
            .map(|c| c.number.to_string())
            .collect()
    };
    assert_eq!(numbers(&after), numbers(&before), "numbers stay");
    for c in &after.characteristics {
        let id = &truth_of[&c.id];
        let state = if edits.changed.contains(id) {
            RevisionState::Changed
        } else if edits.removed.contains(id) {
            RevisionState::Removed
        } else {
            RevisionState::Unchanged
        };
        assert_eq!(c.revision_state, state, "{id}");
        let balloon = after.balloons_of(c.id).next().unwrap();
        assert_eq!(
            after.is_current_sheet(balloon.sheet),
            state != RevisionState::Removed,
            "{id}"
        );
        if state != RevisionState::Removed {
            assert_eq!(c.origin, Origin::CarriedOver);
        }
        if edits.moved.contains(id) {
            assert_eq!(c.status, CharacteristicStatus::Proposed, "flagged: {id}");
        }
        if edits.changed.contains(id) {
            let old = before.characteristic(c.id).unwrap();
            assert_eq!(c.requirement_text, old.requirement_text, "values stay");
        }
    }
    assert_eq!(after.proposals.len(), 1);
    // Removed characteristics leave the report.
    let measured = dimo_core::measured_characteristics(&after);
    assert_eq!(measured.len(), before.characteristics.len() - 1);

    // Accepting the new proposal makes a new characteristic with the next number.
    let pending = after.proposals[0].id;
    session
        .execute(
            Command::AcceptPending {
                ids: vec![pending],
                insert_after: None,
            },
            &mut env,
        )
        .unwrap();
    let added = session.project().characteristics.last().unwrap().clone();
    assert_eq!(added.revision_state, RevisionState::New);
    assert_eq!(added.number.to_string(), "13");
    session.undo(&mut env).unwrap();

    // One undo takes the whole import back, redo brings it again.
    session.undo(&mut env).unwrap();
    assert_eq!(session.project(), &before);
    session.redo(&mut env).unwrap();
    assert_eq!(session.project(), &after);

    // Save, reopen, export byte identical.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("revision.dimo");
    session.save_as(&path, Layout::Zip, &owner()).unwrap();
    drop(session);
    let (reopened, _) = ProjectSession::open(&path, &owner()).unwrap();
    assert_eq!(reopened.project(), &after);
    let reopened_old = dimo_io::project::open_revision(&reopened, before.current_revision, &engine);
    assert!(reopened_old.is_ok(), "the old revision stays readable");
    drop(reopened);
    for format in [ExportFormat::BalloonedPdf, ExportFormat::Csv] {
        let options = RenderOptions {
            format,
            language: Language::En,
            balloons: BalloonMode::PageContent,
            blank_columns: 0,
        };
        let one = dimo_cli::export::export_project(&path, options, None, Some(&engine)).unwrap();
        let two = dimo_cli::export::export_project(&path, options, None, Some(&engine)).unwrap();
        assert_eq!(one, two, "{format:?} is deterministic");
    }
    let _ = env.new_uuid();
}

/// The plan for a drawing with about 200 characteristics, one of them without source text,
/// computes in well under a second
/// (M6 exit criterion "revision update of a 200 characteristic drawing in under 15 minutes";
/// the rest is the user's review). Built from text runs alone, so it needs no PDFium.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "builds the 200 characteristics inline"
)]
fn a_plan_for_200_characteristics_takes_milliseconds() {
    use dimo_core::sheet::{DrawingRevision, Sheet, SheetKind};
    use dimo_core::{Characteristic, DisplayNumber, RevisionId, Sha256Hex, SheetId};
    use dimo_pdf::{RegionRun, TextRun};

    let mut env = FixedEnvironment::new();
    let size = Size {
        width: 2384.0,
        height: 1684.0,
    };
    let revision = |env: &mut FixedEnvironment, name: &str| DrawingRevision {
        id: RevisionId::from_uuid(env.new_uuid()),
        label: String::new(),
        file_name: name.into(),
        sha256: Sha256Hex::of(name.as_bytes()),
        source: dimo_core::DrawingSource::Pdf,
        imported_at: env.now(),
        sheets: vec![Sheet::new(
            SheetId::from_uuid(env.new_uuid()),
            0,
            size,
            SheetKind::VectorText,
        )],
    };
    let a = revision(&mut env, "a.pdf");
    let b = revision(&mut env, "b.pdf");
    let sheet = a.sheets[0].id;
    let mut project = Project::new(dimo_core::ProjectInfo::default(), a.clone());
    let run = |text: String, x: f64, y: f64| {
        let bbox = Rect::new(x, y, 6.0 * text.len() as f64, 10.0);
        RegionRun {
            run: TextRun {
                text,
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
    };
    let mut old_runs = Vec::new();
    let mut new_runs = Vec::new();
    for i in 0..200u32 {
        let (x, y) = (
            40.0 + f64::from(i % 20) * 115.0,
            40.0 + f64::from(i / 20) * 160.0,
        );
        let text = format!("{}.{}", 10 + i, i % 10);
        let mut c = Characteristic::manual(
            CharId::from_uuid(env.new_uuid()),
            DisplayNumber::plain(i + 1),
        );
        let r = run(text.clone(), x, y);
        c.requirement_text.clone_from(&text);
        c.sources = vec![dimo_core::SourceRegion {
            sheet,
            region: grown(&r.frame, 1.0),
            text_source: dimo_core::TextSource::PdfText,
            raw_text: Some(text.clone()),
        }];
        project.characteristics.push(c);
        old_runs.push(r);
        // Every tenth value changes; the rest stays.
        let new_text = if i % 10 == 3 {
            format!("{}.{}", 10 + i, 9 - i % 10)
        } else {
            text
        };
        new_runs.push(run(new_text, x, y));
        // Notes and other text that is not ballooned, the same on both.
        for k in 0..5 {
            let note = format!("NOTE {i}-{k}");
            old_runs.push(run(note.clone(), x, y + 30.0 + f64::from(k) * 20.0));
            new_runs.push(run(note, x, y + 30.0 + f64::from(k) * 20.0));
        }
    }
    // A balloon placed by hand without a source region is carried by position.
    let manual =
        Characteristic::manual(CharId::from_uuid(env.new_uuid()), DisplayNumber::plain(201));
    project.balloons.push(dimo_core::Balloon {
        id: dimo_core::BalloonId::from_uuid(env.new_uuid()),
        characteristic: manual.id,
        sheet,
        position: Point { x: 30.0, y: 1600.0 },
        anchor: Point { x: 20.0, y: 1610.0 },
        style: dimo_core::BalloonStyleOverride::default(),
    });
    project.characteristics.push(manual);
    let old_text = vec![SheetText {
        size,
        runs: old_runs,
    }];
    let new_text = vec![SheetText {
        size,
        runs: new_runs,
    }];
    let started = Instant::now();
    let pairs = pair_sheets(&a, &old_text, &b, &new_text, None);
    let plan = plan_revision(
        &PlanInput {
            project: &project,
            revision: &b,
            old_text: &old_text,
            new_text: &new_text,
            interpreter: &CalloutOnly,
            job_id: None,
        },
        pairs,
        &[],
    );
    let elapsed = started.elapsed();
    eprintln!(
        "plan of 200 characteristics and 1200 runs: {} ms, {:?}",
        elapsed.as_millis(),
        plan.counts
    );
    assert_eq!(plan.counts.unchanged, 180);
    assert_eq!(plan.counts.changed, 20);
    assert_eq!(plan.counts.removed, 0);
    assert_eq!(plan.counts.position_only, 1);
    assert!(elapsed.as_secs() < 5, "{elapsed:?}");
}
