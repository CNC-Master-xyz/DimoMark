//! A.2 (FR-REC-03, FR-REC-09, FR-REC-10, NFR-REC-05): auto detect with the real tolerance
//! engine on the corpus and the fixed synthetic sets does not fall below what it reached when
//! the thresholds were set. The same run as `dimo-cli eval auto-detect`.
//!
//! The thresholds are regression guards a little below the measured values, not targets. The
//! measured values of 2026-12-05 stand next to each threshold.
//!
//! Skips without PDFium like the `dimo-pdf` tests, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::PathBuf;

use dimo_cli::auto_evaluation::{
    AUTO_SEEDS, SET_CORPUS, SET_SYNTHETIC, SET_SYNTHETIC_LAYOUT, run,
};
use dimo_detect::evaluation::Tally;
use dimo_detect::pipeline::confidence::HIGH_CONFIDENCE;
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

/// At least `tenths` tenths of a percent of the tally are correct.
fn reaches(tally: Tally, tenths: usize) -> bool {
    tally.count > 0 && tally.correct * 1000 >= tally.count * tenths
}

#[test]
fn auto_detect_does_not_regress() {
    let Some(engine) = engine() else { return };
    let result = run(&engine, &corpus(), AUTO_SEEDS, true).unwrap();
    let report = result.report(false);
    eprintln!("{report}");
    let evaluation = &result.evaluation;

    // Corpus (test_drawing_1): 23 of 24 found. The miss is c24, a note in the title block;
    // notes are task A.3. Measured: recall 95.8, dimension recall 100, precision 100, all
    // compared fields 100.
    let corpus = evaluation.set(SET_CORPUS);
    assert_eq!(corpus.recall.count, 24, "{report}");
    assert!(corpus.recall.correct >= 23, "{report}");
    assert!(reaches(corpus.dimension_recall, 1000), "{report}");
    assert!(reaches(corpus.precision, 1000), "{report}");
    assert!(reaches(corpus.all_fields, 1000), "{report}");

    // Synthetic sets, 600 dimensions each. Measured: recall 100, precision 100, all compared
    // fields 100 on both.
    for set in [SET_SYNTHETIC, SET_SYNTHETIC_LAYOUT] {
        let m = evaluation.set(set);
        assert_eq!(m.sheets as u64, *AUTO_SEEDS.end(), "{set}\n{report}");
        assert_eq!(m.recall.count, 600, "{set}\n{report}");
        assert!(reaches(m.recall, 995), "{set}\n{report}");
        assert!(reaches(m.precision, 995), "{set}\n{report}");
        assert!(reaches(m.kind, 995), "{set}\n{report}");
        assert!(reaches(m.nominal, 995), "{set}\n{report}");
        assert!(reaches(m.limits, 995), "{set}\n{report}");
        assert!(reaches(m.all_fields, 995), "{set}\n{report}");
    }

    // Calibration: the high band holds most proposals and they are correct. Measured: 100
    // percent correct in the high band on every set.
    let high = evaluation.calibration(|_| true)[0];
    assert_eq!(high.from, HIGH_CONFIDENCE);
    assert!(high.correct.count >= 1000, "{report}");
    assert!(reaches(high.correct, 995), "{report}");

    // Timings: the corpus sheet, the first synthetic sheet and the stress sheet. Detection of
    // the stress sheet (some thousand text runs) stays interactive also in a debug build.
    assert_eq!(result.timings.len(), 3, "{report}");
    let stress = result.timings.last().unwrap();
    assert!(stress.runs > 3000, "{}", stress.runs);
    assert!(
        stress.detection.as_secs_f64() < 10.0,
        "detection of the stress sheet took {:?}",
        stress.detection
    );
}

#[test]
fn a_missing_corpus_directory_is_an_error() {
    let Some(engine) = engine() else { return };
    let missing = corpus().join("no_such_directory");
    assert!(run(&engine, &missing, 1..=1, false).is_err());
}
