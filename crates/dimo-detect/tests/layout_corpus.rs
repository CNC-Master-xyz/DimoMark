//! Layout analysis on the corpus drawings (A.1, FR-DOC-03, FR-DOC-06, FR-DOC-08, spec 08
//! stage 3). Every `corpus/truth/*.layout.json` is compared with what the analysis finds on
//! its drawing; every item must match. The synthetic drawings join in `dimo-cli` (only the
//! CLI may depend on the generator).
//!
//! Skips without PDFium like the `dimo-pdf` tests, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)] // Test crate; rust.md allows unwrap in tests.

use std::path::PathBuf;
use std::time::Instant;

use dimo_core::Rect;
use dimo_core::characteristic::CharacteristicKind;
use dimo_detect::layout::evaluation::{LayoutEvaluation, LayoutTruth, compare};
use dimo_detect::layout::{LayoutOptions, TitleFieldKind, detect_layout};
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
fn every_corpus_layout_is_found_as_expected() {
    let Some(engine) = engine() else { return };
    let mut files: Vec<PathBuf> = std::fs::read_dir(corpus().join("truth"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with(".layout.json"))
        .collect();
    files.sort();
    assert_ne!(files.len(), 0, "no layout truth files");
    let options = LayoutOptions::default();
    let mut evaluation = LayoutEvaluation::default();
    for file in files {
        let truth: LayoutTruth =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        truth.validate().unwrap();
        let name = file
            .file_name()
            .unwrap()
            .to_string_lossy()
            .trim_end_matches(".layout.json")
            .to_owned();
        let pdf = std::fs::read(corpus().join("drawings").join(format!("{name}.pdf"))).unwrap();
        let doc = engine.open(pdf).unwrap();
        for sheet in &truth.sheets {
            let found = detect_layout(&doc, sheet.index as usize, &options).unwrap();
            evaluation.sheets.push(compare(&name, &found, sheet));
        }
    }
    eprintln!("{}", evaluation.report(true));
    assert!(evaluation.all_correct(), "{}", evaluation.report(false));
}

/// What else the analysis says about `test_drawing_1`, beyond the truth file: the frame, the
/// regions to exclude, the views, and that it is fast.
#[test]
fn test_drawing_1_frame_exclusions_and_views() {
    let Some(engine) = engine() else { return };
    let pdf = std::fs::read(corpus().join("drawings/test_drawing_1.pdf")).unwrap();
    let doc = engine.open(pdf).unwrap();
    let options = LayoutOptions::default();
    // Load the page first, so the time is the analysis alone.
    doc.analyze_sheet(0).unwrap();
    let start = Instant::now();
    let layout = detect_layout(&doc, 0, &options).unwrap();
    eprintln!("test_drawing_1 layout in {:?}", start.elapsed());
    eprintln!("{layout:#?}");

    // One border, 44.6 units inside the sheet edge.
    let frame = layout.frame.unwrap();
    assert_eq!(frame.outer, frame.inner);
    assert!((frame.inner.origin.x - 44.6).abs() < 0.5 && (frame.inner.origin.y - 44.6).abs() < 0.5);
    assert_eq!(layout.drawing_area(), Some(frame.inner));

    // The title block and the 16 zone labels are excluded from dimension detection. No truth
    // dimension lies in an excluded region. The one truth note (`BREAK ALL SHARP EDGES AND
    // REMOVE BURRS`) is in the title block: spec 08 stage 3 excludes the title block "except
    // for requirements that must be inspected", which note detection has to handle.
    let excluded = layout.excluded_regions();
    assert_eq!(excluded.len(), 1 + 16, "{excluded:#?}");
    let truth = dimo_core::truth::TruthFile::from_json_str(
        &std::fs::read_to_string(corpus().join("truth/test_drawing_1.truth.json")).unwrap(),
    )
    .unwrap();
    let inside = |r: &Rect, x: f64, y: f64| {
        x >= r.origin.x
            && x <= r.origin.x + r.size.width
            && y >= r.origin.y
            && y <= r.origin.y + r.size.height
    };
    let notes: Vec<&str> = truth
        .characteristics
        .iter()
        .filter(|c| c.kind == CharacteristicKind::Note)
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(notes, vec!["c24"]);
    for c in truth
        .characteristics
        .iter()
        .filter(|c| c.kind != CharacteristicKind::Note)
    {
        assert!(
            !excluded
                .iter()
                .any(|r| inside(r, c.region.center.x, c.region.center.y)),
            "{} lies in an excluded region",
            c.id
        );
    }

    // The empty fields of the title block (DWG NO., REV., MATERIAL, TITLE, FINISH) are not
    // reported, and nothing is taken from outside the block.
    let block = layout.title_block.as_ref().unwrap();
    let kinds: Vec<TitleFieldKind> = block.fields.iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TitleFieldKind::Units,
            TitleFieldKind::Projection,
            TitleFieldKind::Scale
        ]
    );
    assert_eq!(layout.loose_fields, vec![]);
    for field in &block.fields {
        let c = field.region.center();
        assert!(inside(&block.region, c.x, c.y), "{field:#?}");
    }
    // No ruled table besides the title block.
    assert_eq!(layout.tables, vec![]);
    // Views: every cluster lies inside the frame and outside the title block.
    for view in &layout.views {
        let c = view.rect.center();
        assert!(inside(&frame.inner, c.x, c.y), "{view:#?}");
        assert!(!inside(&block.region, c.x, c.y), "{view:#?}");
    }
}
