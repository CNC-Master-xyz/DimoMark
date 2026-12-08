//! OCR with the real PP-OCR models on the corpus drawing (A.30, experimental; FR-REC-04).
//!
//! Only with `--features ocr`. Renders `test_drawing_1` at 300 dpi as if its text were curves,
//! reads it with the ONNX engine and compares the lines with the PDF text of the page. The
//! models and the runtime come from `scripts/fetch-models.sh` (folders `vendor/models` and
//! `vendor/onnxruntime`, or `DIMO_OCR_MODELS` and `DIMO_ORT_LIBRARY`), with their checksums
//! entered in `data/models/manifest.toml`.
//!
//! Skips without models, runtime or PDFium; fails instead with `DIMO_REQUIRE_OCR=1`. The
//! threshold below is a first guess, not a measured value.

#![cfg(feature = "ocr")]
#![allow(clippy::unwrap_used, clippy::print_stderr)] // Test crate; rust.md allows unwrap in tests.

use std::path::PathBuf;

use dimo_core::sheet::SheetKind;
use dimo_detect::pipeline::whole_sheet;
use dimo_detect::{OcrSettings, ocr_sheet};
use dimo_pdf::{PdfEngine, PdfError};
use dimo_vision::models::development_paths;
use dimo_vision::onnx::{OnnxOcr, OnnxOptions};

fn ocr_required() -> bool {
    std::env::var("DIMO_REQUIRE_OCR").is_ok_and(|v| !v.is_empty() && v != "0")
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn skip(why: &str) {
    assert!(!ocr_required(), "DIMO_REQUIRE_OCR is set: {why}");
    eprintln!("SKIPPED ({why})");
}

fn engines() -> Option<(PdfEngine, OnnxOcr)> {
    let (models, runtime) = development_paths(&root());
    let Some(runtime) = runtime.filter(|p| p.is_file()) else {
        skip("ONNX Runtime library missing");
        return None;
    };
    if !models.is_dir() {
        skip("OCR models missing");
        return None;
    }
    let ocr = match OnnxOcr::load(&models, &runtime, OnnxOptions::default()) {
        Ok(ocr) => ocr,
        Err(e) => {
            skip(&format!("OCR engine not loaded: {e}"));
            return None;
        }
    };
    match PdfEngine::start() {
        Ok(pdf) => Some((pdf, ocr)),
        Err(e @ PdfError::LibraryNotFound { .. }) if !ocr_required() => {
            eprintln!("SKIPPED (PDFium missing): {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

// FR-REC-04: most text runs of the page are read by OCR at their place with their text.
#[test]
fn ocr_reads_the_corpus_drawing() {
    let Some((pdf, ocr)) = engines() else { return };
    let bytes = std::fs::read(root().join("corpus/drawings/test_drawing_1.pdf")).unwrap();
    let doc = pdf.open(bytes).unwrap();
    let size = doc.sheet_size(0).unwrap();
    let text = doc.region_text(0, whole_sheet(size)).unwrap();
    let settings = OcrSettings::for_kind(SheetKind::VectorOutlined);
    let started = std::time::Instant::now();
    let read = ocr_sheet(&doc, 0, &ocr, &settings, &|| false).unwrap();
    eprintln!(
        "OCR: {} lines in {} ms",
        read.lines.len(),
        started.elapsed().as_millis()
    );
    let runs: Vec<_> = text
        .runs
        .iter()
        .filter(|r| squeeze(&r.run.text).chars().count() >= 2)
        .collect();
    let found = runs
        .iter()
        .filter(|r| {
            read.lines.iter().any(|l| {
                let (dx, dy) = (
                    l.region.center.x - r.frame.center.x,
                    l.region.center.y - r.frame.center.y,
                );
                dx.hypot(dy) < r.frame.size.width.max(r.frame.size.height)
                    && squeeze(&l.text).contains(&squeeze(&r.run.text))
            })
        })
        .count();
    #[allow(clippy::cast_precision_loss)]
    let recall = found as f64 / runs.len().max(1) as f64;
    eprintln!(
        "OCR recall of PDF runs: {found} of {} ({recall:.2})",
        runs.len()
    );
    for line in &read.lines {
        eprintln!("  {:>4} {:?}", line.confidence.get(), line.text);
    }
    assert!(recall >= 0.5, "recall {recall:.2}");
}
