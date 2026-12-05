//! Annotation detection on the corpus drawing (A.3, FR-CHR-05, FR-CHR-07, FR-REC-06). The
//! drawing is read only. It has no feature control frame, no basic dimension, no note list and
//! no flag; its one note is a statement in the title block (truth c24). The test checks that
//! this note is proposed and that nothing else on the sheet is taken for an annotation. The
//! synthetic documents with frames join in `dimo-cli` (only the CLI may depend on the
//! generator).
//!
//! Skips without PDFium like the `dimo-pdf` tests, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)] // Test crate; rust.md allows unwrap in tests.

use std::path::PathBuf;

use dimo_core::characteristic::{CharacteristicKind, Origin, Unit};
use dimo_core::id::SheetId;
use dimo_core::truth::TruthFile;
use dimo_core::{Environment, FixedEnvironment};
use dimo_detect::layout::{LayoutOptions, detect_layout};
use dimo_detect::{
    AnnotationContext, AnnotationInput, CalloutOnly, NoteWords, SymbolSets, VariableLookup,
    detect_annotations, link_annotations,
};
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

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

#[test]
fn test_drawing_1_gives_its_title_block_note_and_nothing_else() {
    let Some(engine) = engine() else { return };
    let truth = TruthFile::from_json_str(
        &std::fs::read_to_string(corpus().join("truth/test_drawing_1.truth.json")).unwrap(),
    )
    .unwrap();
    let doc = engine
        .open(std::fs::read(corpus().join(&truth.drawing.file)).unwrap())
        .unwrap();
    let runs = doc.text_runs(0).unwrap();
    let paths = doc.vector_paths(0).unwrap();
    let layout = detect_layout(&doc, 0, &LayoutOptions::default()).unwrap();
    let (symbols, words) = (SymbolSets::shipped(), NoteWords::shipped());
    let sheet = SheetId::from_uuid(FixedEnvironment::new().new_uuid());
    let found = detect_annotations(
        AnnotationInput {
            sheet,
            runs: &runs,
            paths: &paths,
            layout: &layout,
        },
        &AnnotationContext {
            interpreter: &CalloutOnly,
            drawing_unit: Unit::Mm,
            thickness: None,
            job_id: None,
            symbols: &symbols,
            words: &words,
        },
    );
    for proposal in &found.proposals {
        eprintln!("{:?}: {}", proposal.kind, proposal.requirement_text);
        assert_eq!(proposal.validate(), Ok(()));
        assert_eq!(proposal.origin, Origin::AutoDetect);
    }

    // FR-CHR-07: the note of the truth (c24) is proposed where it is printed.
    let note = truth
        .characteristics
        .iter()
        .find(|c| c.kind == CharacteristicKind::Note)
        .unwrap();
    let proposed = found
        .proposals
        .iter()
        .find(|p| p.requirement_text == note.requirement_text)
        .unwrap();
    assert_eq!(proposed.kind, CharacteristicKind::Note);
    assert!(proposed.inspect);
    let (a, b) = (proposed.source.region.center, note.region.center);
    assert!(
        (a.x - b.x).abs() < 6.0 && (a.y - b.y).abs() < 6.0,
        "{a:?} {b:?}"
    );

    // Nothing on the sheet is a frame, a basic dimension or a flag, and no dimension text of
    // the truth is claimed.
    let geometric = truth
        .characteristics
        .iter()
        .filter(|c| c.kind == CharacteristicKind::Geometric)
        .count();
    assert_eq!(geometric, 0, "the corpus got a frame: extend this test");
    assert!(
        found
            .proposals
            .iter()
            .all(|p| !matches!(p.kind, CharacteristicKind::Geometric)
                && p.geometric.is_none()
                && p.role == dimo_core::characteristic::DimensionRole::Normal),
        "{:?}",
        found.proposals
    );
    assert_eq!(found.flag_uses.len(), 0);
    assert_eq!(found.frame_attachments.len(), 0);
    assert_eq!(found.variables, VariableLookup::None);
    for expected in &truth.characteristics {
        if expected.kind == CharacteristicKind::Note {
            continue;
        }
        for &run in &found.claimed_runs {
            let c = runs[run].bbox.center();
            let r = &expected.region;
            let inside = (c.x - r.center.x).abs() <= r.size.width / 2.0
                && (c.y - r.center.y).abs() <= r.size.height / 2.0;
            assert!(
                !inside,
                "run `{}` of {} was claimed",
                runs[run].text, expected.id
            );
        }
    }

    let linked = link_annotations(std::slice::from_ref(&found));
    assert_eq!(linked.proposals, found.proposals);
    assert_eq!(linked.flag_links.len(), 0);
}
