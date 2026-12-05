//! A.3 (FR-REC-06, FR-CHR-03 to FR-CHR-08): the annotation detection reads the frames, basic
//! dimensions, notes and flags of the fixed synthetic documents and proposes the note of the
//! corpus drawing. The same run as `dimo-cli eval frames`.
//!
//! The synthetic documents are the only frames there are: the corpus has none. This test
//! therefore says nothing about frames of real drawings.
//!
//! Skips without PDFium like the `dimo-pdf` tests, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::PathBuf;

use dimo_cli::frames_evaluation::{FRAME_SEEDS, run};
use dimo_core::characteristic::CharacteristicKind;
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
fn synthetic_annotations_and_the_corpus_note_are_found() {
    let Some(engine) = engine() else { return };
    let result = run(&engine, &corpus(), FRAME_SEEDS, true).unwrap();
    let report = result.report();
    eprintln!("{report}");

    assert_eq!(result.documents as u64, *FRAME_SEEDS.end());
    assert!(result.frames.expected >= 300, "{}", result.frames.expected);
    // Everything the generator draws with text symbols is read.
    assert!(result.frames.complete(), "{report}");
    assert!(result.attachments.complete(), "{report}");
    assert!(result.basic_dimensions.complete(), "{report}");
    assert!(result.datum_features.complete(), "{report}");
    assert!(result.notes.complete(), "{report}");
    assert!(result.flag_links.complete(), "{report}");
    assert!(result.flags_without_note.complete(), "{report}");
    assert!(result.dimensions_left.complete(), "{report}");
    assert_eq!(result.extra, 0, "{report}");
    // A drawn symbol is not read: the frame is proposed without a frame, never guessed.
    assert_eq!(result.drawn_frames.expected, 13);
    assert!(result.drawn_frames.complete(), "{report}");
    assert!(result.passed());

    // The corpus drawing has no frame. Its title block note (truth c24) is proposed, and
    // nothing on it is taken for a frame, a basic dimension or a flag.
    assert_eq!(result.corpus_frames_expected, 0);
    assert_eq!(result.corpus_notes.expected, 1);
    assert!(result.corpus_notes.complete(), "{report}");
    let sheet = result
        .corpus
        .iter()
        .find(|s| s.drawing == "test_drawing_1")
        .unwrap();
    assert!(
        sheet
            .proposals
            .iter()
            .all(|(kind, _)| *kind != CharacteristicKind::Geometric),
        "{report}"
    );
    assert!(sheet.proposals.contains(&(
        CharacteristicKind::Note,
        "BREAK ALL SHARP EDGES AND REMOVE BURRS".to_owned()
    )));
    assert_eq!(sheet.flags, 0);

    // The stress sheet is the last timing; the detection stays bounded on it.
    let stress = result.timings.last().unwrap();
    assert!(stress.segments > 10_000, "{}", stress.segments);
    assert!(stress.detection.as_secs() < 30, "{:?}", stress.detection);
}

#[test]
fn a_missing_corpus_directory_is_an_error() {
    let Some(engine) = engine() else { return };
    let missing = corpus().join("no_such_directory");
    assert!(run(&engine, &missing, 1..=1, false).is_err());
}
