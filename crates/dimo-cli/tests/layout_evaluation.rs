//! A.1 (FR-DOC-03, FR-DOC-06, FR-DOC-08): the layout analysis finds what the corpus truth and
//! the fixed synthetic layout drawings expect, and reports nothing wrong. The same run as
//! `dimo-cli eval layout`.
//!
//! Skips without PDFium like the `dimo-pdf` tests, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::PathBuf;

use dimo_cli::layout_evaluation::{LAYOUT_SEEDS, SYNTH_PREFIX, run};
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
fn corpus_and_synthetic_layouts_are_found_as_expected() {
    let Some(engine) = engine() else { return };
    let result = run(&engine, &corpus(), LAYOUT_SEEDS, true).unwrap();
    let report = result.report(false);
    eprintln!("{report}");

    let sheets = &result.evaluation.sheets;
    assert!(sheets.iter().any(|s| s.drawing == "test_drawing_1"));
    let synthetic = sheets
        .iter()
        .filter(|s| s.drawing.starts_with(SYNTH_PREFIX))
        .count();
    assert_eq!(synthetic as u64, *LAYOUT_SEEDS.end());
    assert!(result.evaluation.all_correct(), "{report}");

    // Timings: the corpus sheet, the first synthetic sheet and the stress sheet.
    assert_eq!(result.timings.len(), 3);
    let stress = result.timings.last().unwrap();
    assert!(stress.segments > 10_000, "{}", stress.segments);
    assert!(!stress.truncated);
}

#[test]
fn a_missing_corpus_directory_is_an_error() {
    let Some(engine) = engine() else { return };
    let missing = corpus().join("no_such_directory");
    assert!(run(&engine, &missing, 1..=1, false).is_err());
}
