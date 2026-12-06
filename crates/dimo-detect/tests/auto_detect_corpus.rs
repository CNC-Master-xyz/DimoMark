//! Auto detect on the corpus drawing `test_drawing_1` (A.2, FR-REC-03, FR-REC-09, FR-REC-10):
//! every dimension of the truth is proposed once with the right values, nothing of the title
//! block or the zone labels is proposed, a second run with the first run's regions proposes
//! nothing, and a view scope gives the callouts of that view. Since A.3w the note in the title
//! block is proposed too (the annotation stage). The synthetic drawings join in `dimo-cli`
//! (only the CLI may depend on the generator).
//!
//! The truth of `test_drawing_1` is not yet reviewed by the owner, so a pass here means
//! "agrees with the draft truth".
//!
//! Skips without PDFium like the `dimo-pdf` tests, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)] // Test crate; rust.md allows unwrap in tests.

use std::path::PathBuf;

use dimo_core::characteristic::{CharacteristicKind, Origin, SourceRegion, Unit};
use dimo_core::id::SheetId;
use dimo_core::truth::TruthFile;
use dimo_core::{Environment as _, FixedEnvironment};
use dimo_detect::evaluation::engine_for;
use dimo_detect::pipeline::evaluation::{AutoEvaluation, Stages, evaluate_drawing};
use dimo_detect::{DetectContext, DetectScope, UncoveredReason, detect_sheet};
use dimo_pdf::{Document, PdfEngine, PdfError};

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

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

fn open(engine: &PdfEngine) -> (Document, TruthFile) {
    let truth = TruthFile::from_json_str(
        &std::fs::read_to_string(corpus().join("truth/test_drawing_1.truth.json")).unwrap(),
    )
    .unwrap();
    let pdf = std::fs::read(corpus().join(&truth.drawing.file)).unwrap();
    (engine.open(pdf).unwrap(), truth)
}

fn sheet_id() -> SheetId {
    SheetId::from_uuid(FixedEnvironment::new().new_uuid())
}

#[test]
fn every_dimension_of_the_corpus_drawing_is_proposed_once() {
    let Some(engine) = engine() else { return };
    let (doc, truth) = open(&engine);
    let interpreter = engine_for(&truth).unwrap();
    let evaluation = AutoEvaluation {
        sheets: evaluate_drawing(
            &doc,
            &truth,
            "test_drawing_1",
            "corpus",
            &interpreter,
            Stages::Dimensions,
        )
        .unwrap(),
    };
    let report = evaluation.report(|_| true);
    eprintln!("{report}");
    let m = evaluation.set("corpus");
    // 24 truth characteristics: 23 dimensions and the note c24 in the title block. Notes are
    // not proposed by this pipeline (task A.3), so c24 is the one expected miss.
    assert_eq!(m.recall.count, 24, "{report}");
    assert_eq!(m.dimension_recall.count, 23, "{report}");
    assert_eq!(m.dimension_recall.correct, 23, "{report}");
    assert_eq!(m.all_fields.correct, 23, "{report}");
    assert_eq!(m.precision.correct, m.precision.count, "{report}");
    let missed: Vec<&str> = evaluation.sheets[0]
        .truths
        .iter()
        .filter(|t| t.found.is_none())
        .map(|t| t.id.as_str())
        .collect();
    assert_eq!(missed, ["c24"], "{report}");
}

// A.3w: the full pipeline of a detection job (annotations, then dimensions) finds the note
// c24 in the title block as well, and proposes nothing else.
#[test]
fn the_full_pipeline_finds_every_truth_characteristic() {
    let Some(engine) = engine() else { return };
    let (doc, truth) = open(&engine);
    let interpreter = engine_for(&truth).unwrap();
    let evaluation = AutoEvaluation {
        sheets: evaluate_drawing(
            &doc,
            &truth,
            "test_drawing_1",
            "corpus",
            &interpreter,
            Stages::Full,
        )
        .unwrap(),
    };
    let report = evaluation.report(|_| true);
    eprintln!("{report}");
    let m = evaluation.set("corpus");
    assert_eq!((m.recall.correct, m.recall.count), (24, 24), "{report}");
    assert_eq!(m.dimension_recall.correct, 23, "{report}");
    assert_eq!(m.all_fields.correct, 23, "{report}");
    assert_eq!(m.precision.correct, m.precision.count, "{report}");
    assert_eq!(m.precision.count, 24, "{report}");
}

#[test]
fn proposals_carry_what_the_review_queue_needs() {
    let Some(engine) = engine() else { return };
    let (doc, truth) = open(&engine);
    let interpreter = engine_for(&truth).unwrap();
    let sheet = sheet_id();
    let context = DetectContext::new(sheet, &interpreter, Unit::Mm, 12);
    let detection = detect_sheet(&doc, 0, &context, &DetectScope::Sheet).unwrap();
    let result = &detection.result;
    assert_eq!(result.runs, 72);
    // A.3w: the note in the title block (c24) first, then the 23 dimensions.
    assert_eq!(result.proposals.len(), 24);
    assert_eq!(result.links.len(), 0);
    let note = &result.proposals[0].proposal;
    assert_eq!(note.kind, CharacteristicKind::Note);
    assert!(
        note.requirement_text
            .starts_with("BREAK ALL SHARP EDGES AND"),
        "{}",
        note.requirement_text
    );
    assert_eq!(note.origin, Origin::AutoDetect);
    assert!(note.validate().is_ok());
    for p in &result.proposals[1..] {
        let p = &p.proposal;
        assert_eq!(p.origin, Origin::AutoDetect, "{}", p.requirement_text);
        assert_eq!(p.job_id, Some(12));
        assert_eq!(p.source.sheet, sheet);
        assert_eq!(
            p.source.raw_text.as_deref(),
            Some(p.requirement_text.as_str())
        );
        assert_eq!(p.engines.len(), 3);
        assert!(p.parse_error.is_none());
        assert!(p.validate().is_ok(), "{}", p.requirement_text);
        let confidence = p.confidence.as_ref().unwrap();
        assert!(confidence.is_valid());
        assert_ne!(confidence.fields.len(), 0);
    }
    // Stacked deviations are part of their callout (corpus note 4).
    let texts: Vec<&str> = result
        .proposals
        .iter()
        .map(|p| p.proposal.requirement_text.as_str())
        .collect();
    for text in [
        "Ø30 H7 +0.0203 -0",
        "100 +0 \u{2212}0.6",
        "90.0° +0.0° \u{2212}0.1°",
        "Ø8 f7 -0.0127 -0.0279",
    ] {
        assert!(texts.contains(&text), "{text} not in {texts:?}");
    }
    // Repeated callouts stay separate characteristics (corpus note 5).
    assert_eq!(texts.iter().filter(|t| t.starts_with("Ø8 f7")).count(), 3);

    // Every run is either in a proposal or reported: the title block and the zone labels as
    // layout regions, nothing else on this sheet. The note is in a proposal now.
    assert!(
        result
            .uncovered
            .iter()
            .all(|u| u.reason == UncoveredReason::LayoutRegion),
        "{:?}",
        result.uncovered
    );
    assert!(
        !result
            .uncovered
            .iter()
            .any(|u| u.text.starts_with("BREAK ALL SHARP EDGES"))
    );
    assert!(detection.layout.title_block.is_some());

    // A second run with the regions of the first proposes nothing (no duplicates).
    let existing: Vec<SourceRegion> = result
        .proposals
        .iter()
        .map(|p| p.proposal.source.clone())
        .collect();
    let again = detect_sheet(
        &doc,
        0,
        &DetectContext {
            existing: &existing,
            ..context
        },
        &DetectScope::Sheet,
    )
    .unwrap();
    assert_eq!(again.result.proposals.len(), 0);
    assert_eq!(again.result.skipped_existing, 24);

    // One view of the layout as scope: only callouts inside it, fewer than on the sheet.
    let view = detection.layout.views.first().unwrap().rect;
    let scoped = detect_sheet(&doc, 0, &context, &DetectScope::View(view)).unwrap();
    let count = scoped.result.proposals.len();
    assert!(count > 0 && count < 24, "{count}");
    for p in &scoped.result.proposals {
        let c = p.proposal.source.region.center;
        assert!(c.x >= view.origin.x && c.x <= view.origin.x + view.size.width);
        assert!(c.y >= view.origin.y && c.y <= view.origin.y + view.size.height);
    }
}
