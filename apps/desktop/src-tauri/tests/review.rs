//! Review queue and coverage view through the session (A.10, FR-REV-01 to FR-REV-07): the dev
//! fill on the demo drawing, the queue order, batch steps as one undo step, and the coverage of
//! the demo drawing with characteristics, pending proposals and ignored regions.
//!
//! Needs PDFium. Skips without it, fails instead with `CI=true` or `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use dimo_core::review::ReviewBatch;
use dimo_core::{
    Command, IgnoredRegion, Language, Permille, ReviewFilter, ReviewItem, review_queue,
};
use dimo_desktop::review::{TextCache, coverage, explanation, fill_review, run_batch};
use dimo_desktop::session::AppSession;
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

#[test]
fn filled_queue_sorts_accepts_and_undoes() {
    let Some(tiles) = service() else { return };
    let mut session = demo_session(&tiles);
    fill_review(&mut session, &tiles, 24).unwrap();
    let project = session.project().unwrap();
    assert_eq!(project.proposals.len(), 24);
    assert!(project.characteristics.is_empty(), "proposals are not data");

    let queue = review_queue(project, &ReviewFilter::default());
    assert_eq!(queue.entries.len(), 24);
    let overall: Vec<u16> = queue
        .entries
        .iter()
        .map(|e| e.confidence.as_ref().unwrap().overall.get())
        .collect();
    assert!(overall.windows(2).all(|w| w[0] <= w[1]), "{overall:?}");
    assert!(queue.entries.iter().any(|e| !e.low_fields.is_empty()));

    // The card explains the limits of a proposal that has a rule.
    let with_rule = queue
        .entries
        .iter()
        .find(|e| match e.item {
            ReviewItem::Proposal { id } => {
                project.proposal(id).unwrap().proposal.derivation.is_some()
            }
            ReviewItem::Characteristic { .. } => false,
        })
        .unwrap();
    let text = explanation(project, with_rule.item, Language::De).unwrap();
    assert!(text.is_some_and(|t| !t.is_empty()));

    // Accept above 900 permille: one undo step, never existing characteristics changed.
    let high = queue
        .entries
        .iter()
        .filter(|e| e.confidence.as_ref().unwrap().overall >= Permille::new(900).unwrap())
        .count();
    assert!(high > 0);
    run_batch(
        &mut session,
        ReviewBatch::AcceptAbove {
            threshold: Permille::new(900).unwrap(),
            sheet: None,
        },
    )
    .unwrap();
    let project = session.project().unwrap();
    assert_eq!(project.characteristics.len(), high);
    assert_eq!(project.proposals.len(), 24 - high);
    session.undo().unwrap();
    assert_eq!(session.project().unwrap().proposals.len(), 24);
    assert_eq!(session.project().unwrap().characteristics.len(), 0);

    // Nothing to do runs as an empty step.
    let none = run_batch(&mut session, ReviewBatch::DiscardRejected { sheet: None }).unwrap();
    assert!(none.patch.is_empty());
}

#[test]
fn coverage_counts_what_nothing_covers() {
    let Some(tiles) = service() else { return };
    let mut session = demo_session(&tiles);
    let cache = TextCache::default();
    let key = session.drawing_key().unwrap();
    let sheet = session.project().unwrap().revisions[0].sheets[0].id;

    let started = Instant::now();
    let empty = coverage(&tiles, &cache, session.project().unwrap(), &key, sheet, 0).unwrap();
    let first = started.elapsed();
    assert!(empty.has_text);
    assert!(empty.runs > 0);
    assert_eq!(empty.uncovered.len(), usize::try_from(empty.runs).unwrap());
    let started = Instant::now();
    coverage(&tiles, &cache, session.project().unwrap(), &key, sheet, 0).unwrap();
    eprintln!(
        "coverage of test_drawing_1: {} runs, first {first:?}, cached {:?}",
        empty.runs,
        started.elapsed()
    );

    // Pending proposals cover their text, so the uncovered count drops.
    fill_review(&mut session, &tiles, 24).unwrap();
    let filled = coverage(&tiles, &cache, session.project().unwrap(), &key, sheet, 0).unwrap();
    assert!(
        filled.uncovered.len() < empty.uncovered.len(),
        "{} of {}",
        filled.uncovered.len(),
        empty.uncovered.len()
    );
    // A callout text of the truth, read as a proposal, is covered.
    assert!(
        !filled.uncovered.iter().any(|u| u.text.contains("H7")),
        "{:?}",
        filled.uncovered
    );

    // A rejected proposal does not cover its text: rejected is not "needs no characteristic".
    run_batch(&mut session, ReviewBatch::RejectSheet { sheet }).unwrap();
    let rejected = coverage(&tiles, &cache, session.project().unwrap(), &key, sheet, 0).unwrap();
    assert_eq!(rejected.uncovered, empty.uncovered);
    session.undo().unwrap();

    // Ignoring an uncovered run takes it out; undo brings it back.
    let first_left = filled.uncovered[0].clone();
    session
        .execute(Command::IgnoreRegions {
            sheet,
            regions: vec![IgnoredRegion {
                region: first_left.region,
                text: first_left.text.clone(),
            }],
        })
        .unwrap();
    let ignored = coverage(&tiles, &cache, session.project().unwrap(), &key, sheet, 0).unwrap();
    assert_eq!(ignored.uncovered.len(), filled.uncovered.len() - 1);
    assert!(!ignored.uncovered.contains(&first_left));

    // Accepted characteristics cover their text as the proposals did.
    let ids: Vec<_> = session
        .project()
        .unwrap()
        .proposals
        .iter()
        .map(|p| p.id)
        .collect();
    session
        .execute(Command::AcceptPending {
            ids,
            insert_after: None,
        })
        .unwrap();
    let accepted = coverage(&tiles, &cache, session.project().unwrap(), &key, sheet, 0).unwrap();
    assert_eq!(accepted.uncovered, ignored.uncovered);
    session.undo().unwrap();
    session.undo().unwrap();
    let back = coverage(&tiles, &cache, session.project().unwrap(), &key, sheet, 0).unwrap();
    assert_eq!(back.uncovered, filled.uncovered);
}
