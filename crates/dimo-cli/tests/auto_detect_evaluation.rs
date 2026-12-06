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
    AUTO_SEEDS, SET_CORPUS, SET_SYNTHETIC, SET_SYNTHETIC_CLUTTER, SET_SYNTHETIC_LAYOUT, run,
};
use dimo_detect::evaluation::Tally;
use dimo_detect::pipeline::confidence::HIGH_CONFIDENCE;
use dimo_detect::pipeline::evaluation::Stages;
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
    let result = run(&engine, &corpus(), AUTO_SEEDS, true, Stages::Dimensions).unwrap();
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

    // Synthetic clutter: the layout sheets with neighbouring dimensions, hole callouts in three
    // runs and 360 distractors. Measured: 880 of 880 found, all compared fields 100, precision
    // 78.6 (880 of 1120 proposals). The false positives are the 120 free numbers and the 63
    // roughness values after `Ra` (all below the high band) and the 57 bare roughness values
    // at their symbol (in the high band: a known weakness, surface texture symbols are not
    // recognized yet). No view label is proposed.
    let clutter = evaluation.set(SET_SYNTHETIC_CLUTTER);
    assert_eq!(clutter.recall.count, 880, "{report}");
    assert!(reaches(clutter.recall, 995), "{report}");
    assert!(reaches(clutter.all_fields, 995), "{report}");
    assert!(reaches(clutter.precision, 770), "{report}");
    let distractor = |label: &str| {
        result
            .distractors
            .iter()
            .find(|d| d.kind == label)
            .unwrap_or_else(|| {
                panic!(
                    "no distractor {label}
{report}"
                )
            })
    };
    assert_eq!(distractor("view label").proposed, 0, "{report}");
    assert_eq!(
        distractor("free number, no line near it").proposed_high,
        0,
        "{report}"
    );
    assert_eq!(
        distractor("roughness value after Ra").proposed_high,
        0,
        "{report}"
    );

    // Calibration. Without clutter every proposal of the high band is correct (measured 100
    // percent of 1137). With clutter the bare roughness values pull the high band down to
    // 91.5 percent of 668; over all sets 96.8 percent of 1805. Below the high band the
    // clutter set is mostly false positives (measured: 226 of 226 correct from 750 to 899,
    // 43 of 226 from 500 to 749), which is what the bands are for.
    let tidy = evaluation.calibration(|s| s.set != SET_SYNTHETIC_CLUTTER)[0];
    assert_eq!(tidy.from, HIGH_CONFIDENCE);
    assert!(tidy.correct.count >= 1100, "{report}");
    assert!(reaches(tidy.correct, 995), "{report}");
    let all = evaluation.calibration(|_| true);
    assert!(reaches(all[0].correct, 960), "{report}");
    let cluttered = evaluation.calibration(|s| s.set == SET_SYNTHETIC_CLUTTER);
    assert!(reaches(cluttered[0].correct, 900), "{report}");
    assert!(!reaches(cluttered[2].correct, 500), "{report}");

    // Timings: the corpus sheet, the first cluttered sheet and the stress sheet. Detection of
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

/// A.3w: the full pipeline (dimensions, frames, basic dimensions, notes, flag notes, title
/// block and tables, over whole documents) as `dimo detect` and the app run it. Measured on
/// 2026-12-06; the numbers stand next to each threshold.
#[test]
fn the_full_pipeline_does_not_regress() {
    let Some(engine) = engine() else { return };
    let result = run(&engine, &corpus(), AUTO_SEEDS, true, Stages::Full).unwrap();
    let report = result.report(false);
    eprintln!("{report}");
    let evaluation = &result.evaluation;

    // Corpus: 24 of 24, the note c24 included (NFR-REC-01). Measured: recall, precision and
    // all compared fields 100.
    let corpus = evaluation.set(SET_CORPUS);
    assert_eq!(corpus.recall.count, 24, "{report}");
    assert!(reaches(corpus.recall, 1000), "{report}");
    assert!(reaches(corpus.precision, 1000), "{report}");
    assert!(reaches(corpus.all_fields, 1000), "{report}");

    // Synthetic sets: all 600 dimensions each with all fields. Measured precision 100 on the
    // plain set and 89.0 (600 of 674) on the layout set: the 74 extra proposals are the
    // material and general tolerance statements of the title block (measured texts: 1.4301,
    // C45E, DIN ISO 2768-1 c, EN AW-6082, ISO 2768-fH, ISO 2768-m, ISO 2768-mK, S235JR), which
    // the synthetic truth does not list. None of them is in the high band.
    let layout_extras: Vec<_> = evaluation
        .sheets
        .iter()
        .filter(|s| s.set == SET_SYNTHETIC_LAYOUT)
        .flat_map(|s| s.false_positives.iter())
        .collect();
    assert!(
        layout_extras.iter().all(|f| f.confidence < HIGH_CONFIDENCE),
        "{report}"
    );
    let mut extras: Vec<&str> = layout_extras.iter().map(|f| f.text.as_str()).collect();
    extras.sort_unstable();
    extras.dedup();
    eprintln!("extra proposals of the layout set: {extras:?}");
    for (set, precision) in [(SET_SYNTHETIC, 995), (SET_SYNTHETIC_LAYOUT, 870)] {
        let m = evaluation.set(set);
        assert_eq!(m.recall.count, 600, "{set}\n{report}");
        assert!(reaches(m.recall, 995), "{set}\n{report}");
        assert!(reaches(m.all_fields, 995), "{set}\n{report}");
        assert!(reaches(m.precision, precision), "{set}\n{report}");
    }

    // Synthetic clutter. Measured: 880 of 880, all fields 100, precision 73.7 (880 of 1194).
    // The distractors behave as in the dimension only run; the bare roughness values at their
    // symbol are still proposed in the high band.
    let clutter = evaluation.set(SET_SYNTHETIC_CLUTTER);
    assert_eq!(clutter.recall.count, 880, "{report}");
    assert!(reaches(clutter.recall, 995), "{report}");
    assert!(reaches(clutter.all_fields, 995), "{report}");
    assert!(reaches(clutter.precision, 720), "{report}");
    for label in ["free number, no line near it", "roughness value after Ra"] {
        let d = result.distractors.iter().find(|d| d.kind == label).unwrap();
        assert_eq!(d.proposed_high, 0, "{label}\n{report}");
    }
    let view = result.distractors.iter().find(|d| d.kind == "view label");
    assert_eq!(view.unwrap().proposed, 0, "{report}");

    // Calibration without clutter: every proposal of the high band is correct (measured 1137
    // of 1137).
    let tidy = evaluation.calibration(|s| s.set != SET_SYNTHETIC_CLUTTER)[0];
    assert!(tidy.correct.count >= 1100, "{report}");
    assert!(reaches(tidy.correct, 995), "{report}");
}

#[test]
fn a_missing_corpus_directory_is_an_error() {
    let Some(engine) = engine() else { return };
    let missing = corpus().join("no_such_directory");
    assert!(run(&engine, &missing, 1..=1, false, Stages::Full).is_err());
}
