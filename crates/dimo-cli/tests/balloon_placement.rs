//! A.11 (FR-BAL-08, spec 08 stage 9): the balloons of auto detect on the synthetic sheets with
//! clutter lie on the sheet, cover no text and no other balloon, and do not depend on the run.
//! Also times auto detect with placement on the dense A0 stress sheet.
//!
//! Skips without PDFium like the `dimo-pdf` tests, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::time::Instant;

use dimo_core::characteristic::Unit;
use dimo_core::geometry::{Point, Rect, Size};
use dimo_core::id::SheetId;
use dimo_core::{Environment as _, FixedEnvironment};
use dimo_detect::pipeline::placement::{EDGE_MARGIN, default_balloon_size};
use dimo_detect::{CalloutOnly, DetectContext, DetectScope, detect_sheet};
use dimo_pdf::{PdfEngine, PdfError};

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

fn balloon_rect(p: Point) -> Rect {
    let size = default_balloon_size();
    Rect::new(
        p.x - size.width / 2.0,
        p.y - size.height / 2.0,
        size.width,
        size.height,
    )
}

fn apart(a: &Rect, b: &Rect) -> bool {
    a.origin.x + a.size.width <= b.origin.x
        || b.origin.x + b.size.width <= a.origin.x
        || a.origin.y + a.size.height <= b.origin.y
        || b.origin.y + b.size.height <= a.origin.y
}

fn sheet_id() -> SheetId {
    SheetId::from_uuid(FixedEnvironment::new().new_uuid())
}

#[test]
fn balloons_of_clutter_sheets_are_clear_of_text_and_each_other() {
    let Some(engine) = engine() else { return };
    let size = Size {
        width: dimo_synth::SHEET_WIDTH,
        height: dimo_synth::SHEET_HEIGHT,
    };
    let mut total = 0;
    for seed in [1, 7, 23, 42] {
        let drawing = dimo_synth::generate_with(
            seed,
            15,
            dimo_synth::Options {
                layout: true,
                clutter: true,
            },
        )
        .unwrap();
        let doc = engine.open(drawing.pdf.clone()).unwrap();
        let run = || {
            let context = DetectContext::new(sheet_id(), &CalloutOnly, Unit::Mm, 1);
            detect_sheet(&doc, 0, &context, &DetectScope::Sheet).unwrap()
        };
        let detection = run();
        let proposals = &detection.result.proposals;
        assert!(proposals.len() >= 20, "seed {seed}: {}", proposals.len());
        total += proposals.len();

        // Every run of the sheet, found or not, is an obstacle.
        let text = doc
            .region_text(0, dimo_detect::pipeline::whole_sheet(size))
            .unwrap();
        let boxes: Vec<Rect> = proposals
            .iter()
            .map(|p| balloon_rect(p.proposal.placement.position))
            .collect();
        for (i, b) in boxes.iter().enumerate() {
            assert!(b.origin.x >= EDGE_MARGIN - 1e-9 && b.origin.y >= EDGE_MARGIN - 1e-9);
            assert!(b.origin.x + b.size.width <= size.width - EDGE_MARGIN + 1e-9);
            assert!(b.origin.y + b.size.height <= size.height - EDGE_MARGIN + 1e-9);
            for r in &text.runs {
                assert!(
                    apart(b, &r.run.bbox),
                    "seed {seed}: balloon {i} covers {:?}",
                    r.run.text
                );
            }
            for (j, other) in boxes.iter().enumerate().skip(i + 1) {
                assert!(apart(b, other), "seed {seed}: balloons {i} and {j} touch");
            }
        }

        // Same input, same placements.
        let again = run();
        let places = |d: &dimo_detect::SheetDetection| -> Vec<_> {
            d.result
                .proposals
                .iter()
                .map(|p| p.proposal.placement)
                .collect()
        };
        assert_eq!(places(&detection), places(&again), "seed {seed}");
    }
    eprintln!("{total} balloons checked");
}

#[test]
fn the_dense_stress_sheet_is_detected_and_placed_in_time() {
    let Some(engine) = engine() else { return };
    let doc = engine.open(dimo_synth::generate_stress(1, 1)).unwrap();
    let context = DetectContext::new(sheet_id(), &CalloutOnly, Unit::Mm, 1);
    let started = Instant::now();
    let detection = detect_sheet(&doc, 0, &context, &DetectScope::Sheet).unwrap();
    let elapsed = started.elapsed();
    eprintln!(
        "stress sheet: {} proposals from {} runs in {elapsed:?} (debug build)",
        detection.result.proposals.len(),
        detection.result.runs
    );
    assert!(detection.result.proposals.len() > 100);
    assert!(elapsed.as_secs_f64() < 60.0, "{elapsed:?}");
}
