//! Auto detect in the app through the session (A.12, FR-REC-03, FR-REV-06, ADR 0006): one
//! undo step, a second run adds nothing, cancel adds nothing, a changed project adds nothing,
//! existing balloons are kept clear of, and the title block offer is one undo step.
//!
//! Needs PDFium. Skips without it, fails instead with `CI=true` or `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use dimo_core::{BalloonMove, Command, Point, Project, TitleBlock, TitleBlockField, TitleBlockKey};
use dimo_desktop::detection::{
    Applied, Detected, DetectionScope, apply, basis, detect, take_over, title_block_offer,
};
use dimo_desktop::session::AppSession;
use dimo_detect::{DetectedTitleBlock, TakeOver};
use dimo_pdf::tiles::{TileConfig, TileService};
use dimo_pdf::{PdfEngine, PdfError};

fn pdfium_required() -> bool {
    std::env::var("CI").is_ok_and(|v| v == "true")
        || std::env::var("DIMO_REQUIRE_PDFIUM").is_ok_and(|v| !v.is_empty() && v != "0")
}

fn service() -> Option<Arc<TileService>> {
    match PdfEngine::start() {
        Ok(engine) => Some(Arc::new(TileService::new(engine, TileConfig::default()))),
        Err(e @ PdfError::LibraryNotFound { .. }) if !pdfium_required() => {
            eprintln!("SKIPPED (PDFium missing): {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn drawing() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("../../../corpus/drawings/test_drawing_1.pdf")
}

fn demo_session(tiles: &Arc<TileService>) -> AppSession {
    let mut session = AppSession::new(None);
    session
        .create_from_drawing(tiles, &drawing(), false)
        .unwrap();
    session
}

fn run(session: &AppSession, tiles: &TileService, scope: DetectionScope) -> Detected {
    let basis = basis(session, tiles, scope).unwrap();
    detect(&basis, &AtomicBool::new(false), &mut |_, _| {}).unwrap()
}

/// Runs a detection on `scope` and adds what it found.
fn run_and_apply(
    session: &mut AppSession,
    tiles: &TileService,
    scope: DetectionScope,
) -> dimo_desktop::detection::DetectionSummary {
    let stamp = session.change_stamp().unwrap();
    let found = run(session, tiles, scope);
    match apply(session, stamp, found).unwrap() {
        Applied::Done { summary, .. } => summary,
        Applied::ProjectChanged => panic!("the project did not change"),
    }
}

fn project(session: &AppSession) -> &Project {
    session.project().unwrap()
}

// A.12 acceptance: the proposals of all sheets go into the queue as one undo step; nothing
// becomes a characteristic; a second run adds nothing; undo removes them all.
#[test]
fn detection_adds_proposals_in_one_undo_step() {
    let Some(tiles) = service() else { return };
    let mut session = demo_session(&tiles);
    let started = Instant::now();
    let summary = run_and_apply(&mut session, &tiles, DetectionScope::AllSheets);
    eprintln!(
        "detection on test_drawing_1: {} ms, {} proposals, {} links",
        started.elapsed().as_millis(),
        summary.added,
        summary.links
    );
    let p = project(&session);
    assert!(summary.added > 10, "{summary:?}");
    assert_eq!(p.proposals.len(), summary.added as usize);
    assert!(p.characteristics.is_empty(), "proposals are not data");
    assert_eq!(summary.sheets.len(), 1);
    assert!(summary.sheets[0].has_text);
    assert_eq!(summary.sheets[0].added, summary.added);
    assert!(p.proposals.iter().all(|q| q.proposal.validate().is_ok()));
    let jobs: Vec<Option<u32>> = p.proposals.iter().map(|q| q.proposal.job_id).collect();
    assert!(jobs.iter().all(|j| *j == Some(1)), "{jobs:?}");

    // Nothing the project has already is proposed again, pending or rejected.
    let first = p.proposals[0].id;
    session
        .execute(Command::SetProposalsRejected {
            ids: vec![first],
            rejected: true,
        })
        .unwrap();
    let again = run_and_apply(&mut session, &tiles, DetectionScope::AllSheets);
    assert_eq!(again.added, 0, "{again:?}");
    assert_eq!(again.sheets[0].skipped_existing, summary.added);
    assert_eq!(project(&session).proposals.len(), summary.added as usize);

    // Undo the reject, then the detection: one step removes every proposal.
    session.undo().unwrap();
    session.undo().unwrap();
    assert_eq!(project(&session).proposals.len(), 0);
}

// The current sheet alone works the same; the run names the sheet.
#[test]
fn one_sheet_scope() {
    let Some(tiles) = service() else { return };
    let mut session = demo_session(&tiles);
    let sheet = project(&session).revisions[0].sheets[0].id;
    let summary = run_and_apply(&mut session, &tiles, DetectionScope::Sheet { sheet });
    assert_eq!(summary.sheets.len(), 1);
    assert_eq!(summary.sheets[0].sheet, sheet);
    assert_eq!(summary.sheets[0].number, 1);
    assert!(summary.added > 0);
    let unknown = dimo_core::SheetId::from_uuid(uuid_of(7));
    assert!(basis(&session, &tiles, DetectionScope::Sheet { sheet: unknown }).is_err());
}

fn uuid_of(n: u8) -> uuid::Uuid {
    uuid::Uuid::from_bytes([n; 16])
}

// A cancelled job proposes nothing; a project that changed meanwhile gets nothing either.
#[test]
fn cancel_and_change_add_nothing() {
    let Some(tiles) = service() else { return };
    let mut session = demo_session(&tiles);
    let b = basis(&session, &tiles, DetectionScope::AllSheets).unwrap();
    let cancelled = detect(&b, &AtomicBool::new(true), &mut |_, _| {});
    assert!(matches!(
        cancelled,
        Err(dimo_desktop::job::JobStop::Cancelled)
    ));
    assert_eq!(project(&session).proposals.len(), 0);
    assert!(!session.has_unsaved_changes());

    let stamp = session.change_stamp().unwrap();
    let found = run(&session, &tiles, DetectionScope::AllSheets);
    let p = project(&session);
    let sheet = p.revisions[0].sheets[0].id;
    session
        .execute(Command::UpdateSheet {
            sheet,
            values: vec![dimo_core::SheetField::ScaleDrawing(2)],
        })
        .unwrap();
    assert_eq!(
        apply(&mut session, stamp, found).unwrap(),
        Applied::ProjectChanged
    );
    assert_eq!(project(&session).proposals.len(), 0);
}

fn overlap(a: Point, b: Point, side: f64) -> bool {
    (a.x - b.x).abs() < side && (a.y - b.y).abs() < side
}

// FR-BAL-08: a balloon that stands where a proposal's balloon would go pushes it away.
#[test]
fn existing_balloons_are_kept_clear_of() {
    let Some(tiles) = service() else { return };
    let mut session = demo_session(&tiles);
    run_and_apply(&mut session, &tiles, DetectionScope::AllSheets);
    let p = project(&session).clone();
    let (kept, second) = (&p.proposals[0], &p.proposals[1]);
    let wanted = second.proposal.placement.position;
    // Accept the first, move its balloon onto the place of the second, drop the rest.
    session
        .execute(Command::AcceptPending {
            ids: vec![kept.id],
            insert_after: None,
        })
        .unwrap();
    let balloon = project(&session).balloons[0].id;
    session
        .execute(Command::MoveBalloons {
            moves: vec![BalloonMove {
                id: balloon,
                position: wanted,
                anchor: None,
            }],
        })
        .unwrap();
    let rest: Vec<_> = project(&session).proposals.iter().map(|q| q.id).collect();
    session
        .execute(Command::DiscardProposals { ids: rest })
        .unwrap();

    run_and_apply(&mut session, &tiles, DetectionScope::AllSheets);
    let again = project(&session)
        .proposals
        .iter()
        .find(|q| q.proposal.source == second.proposal.source)
        .unwrap();
    let side = dimo_detect::default_balloon_size().width;
    assert!(
        !overlap(again.proposal.placement.position, wanted, side),
        "{:?} on {wanted:?}",
        again.proposal.placement
    );
    // No new balloon covers the standing one.
    for q in &project(&session).proposals {
        assert!(
            !overlap(q.proposal.placement.position, wanted, side),
            "{q:?}"
        );
    }
}

// FR-DOC-08: what the title block offers is taken over as one undo step, never by the run.
#[test]
fn title_block_offer_is_one_undo_step() {
    let Some(tiles) = service() else { return };
    let mut session = demo_session(&tiles);
    let summary = run_and_apply(&mut session, &tiles, DetectionScope::AllSheets);
    eprintln!("title block offer: {:?}", summary.title_block);
    let p = project(&session);
    assert!(
        p.revisions[0].sheets[0].title_block.is_none(),
        "the run does not store the title block"
    );
    // The demo drawing names units, projection and scale; none of them is a setting.
    let offer = summary
        .title_block
        .expect("the demo title block is offered");
    assert_eq!(offer.fields.len(), 3, "{:?}", offer.fields);
    assert_eq!(offer.settings, []);
    let chosen: Vec<TakeOver> = offer
        .settings
        .iter()
        .filter(|s| s.available)
        .map(|s| s.setting)
        .collect();
    let before = project(&session).clone();
    let taken = take_over(&mut session, &offer.blocks, &chosen).unwrap();
    assert!(!taken.patched.patch.is_empty());
    assert!(
        project(&session).revisions[0].sheets[0]
            .title_block
            .is_some()
    );
    assert_eq!(
        title_block_offer(&session, offer.blocks.clone()).unwrap(),
        None,
        "nothing left to offer"
    );
    session.undo().unwrap();
    assert_eq!(project(&session), &before);
}

fn field(key: TitleBlockKey, text: &str) -> TitleBlockField {
    TitleBlockField {
        key,
        text: text.into(),
        region: None,
        confidence: None,
    }
}

// FR-DOC-08, M3 decision 22: part number and general tolerance taken over through the app;
// characteristics that follow the general tolerance get the offer to update, a stale block
// of a sheet the project does not have changes nothing.
#[test]
fn title_block_settings_are_taken_over() {
    let Some(tiles) = service() else { return };
    let mut session = demo_session(&tiles);
    run_and_apply(&mut session, &tiles, DetectionScope::AllSheets);
    let ids: Vec<_> = project(&session).proposals.iter().map(|q| q.id).collect();
    session
        .execute(Command::AcceptPending {
            ids,
            insert_after: None,
        })
        .unwrap();
    let sheet = project(&session).revisions[0].sheets[0].id;
    let block = |sheet| DetectedTitleBlock {
        sheet,
        title_block: TitleBlock {
            region: None,
            fields: vec![
                field(TitleBlockKey::PartNumber, "A-100"),
                field(TitleBlockKey::GeneralTolerance, "ISO 2768-mK"),
            ],
        },
    };

    let stale = [block(dimo_core::SheetId::from_uuid(uuid_of(9)))];
    let all = [TakeOver::PartNumber, TakeOver::GeneralTolerance];
    let nothing = take_over(&mut session, &stale, &all).unwrap();
    assert!(nothing.patched.patch.is_empty());
    assert_eq!(project(&session).info.part_number, "");

    let before = project(&session).clone();
    let taken = take_over(&mut session, &[block(sheet)], &all).unwrap();
    let p = project(&session);
    assert_eq!(p.info.part_number, "A-100");
    assert!(p.settings.tolerance.general.is_some());
    assert!(
        taken.general_offer.is_some_and(|o| o.count > 0),
        "characteristics without a tolerance follow the new general tolerance"
    );
    session.undo().unwrap();
    assert_eq!(project(&session), &before);
}
