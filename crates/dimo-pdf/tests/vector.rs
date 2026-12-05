//! Vector paths and outlined glyph classification against the real PDFium library (A.1,
//! FR-DOC-03, spec 08 stages 1 and 3).
//!
//! Skips without PDFium like `pdfium.rs`, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::Instant;

use dimo_core::sheet::SheetKind;
use dimo_core::{Point, Rect};
use dimo_pdf::{LineSegment, PdfEngine, PdfError};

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

fn corpus_drawing(name: &str) -> Vec<u8> {
    let path = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("../../corpus/drawings")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// A one page PDF: `page` goes into the page dictionary, `content` is the content stream and
/// `extra` objects follow from number 5.
fn pdf(page: &str, content: &str, extra: &[&str]) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!("<< /Type /Page /Parent 2 0 R {page} /Contents 4 0 R >>"),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
    ];
    objects.extend(extra.iter().map(|s| (*s).to_owned()));
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn segment(x0: f64, y0: f64, x1: f64, y1: f64) -> LineSegment {
    LineSegment {
        from: Point { x: x0, y: y0 },
        to: Point { x: x1, y: y1 },
    }
}

fn close(a: &LineSegment, b: &LineSegment) -> bool {
    let d = |p: Point, q: Point| (p.x - q.x).abs() < 1e-3 && (p.y - q.y).abs() < 1e-3;
    d(a.from, b.from) && d(a.to, b.to)
}

#[test]
fn lines_rectangles_and_curves_come_in_sheet_space() {
    let Some(engine) = engine() else { return };
    // A line, a stroked rectangle, a thin filled bar, a filled arrow head and a stroked curve.
    let content = "1 w 10 190 m 110 190 l S\n\
                   50 50 100 40 re S\n\
                   0 0 0 rg 200 100 150 1 re f\n\
                   300 20 m 310 22 l 310 18 l h f\n\
                   20 20 m 20 30 30 40 40 40 c S";
    let doc = engine
        .open(pdf("/MediaBox [0 0 400 200]", content, &[]))
        .unwrap();
    let paths = doc.vector_paths(0).unwrap();
    assert!(!paths.truncated);
    // Sheet space has y downward: page y 190 is sheet y 10.
    assert!(close(&paths.segments[0], &segment(10.0, 10.0, 110.0, 10.0)));
    // Four edges of the rectangle, then the centre line of the bar.
    assert_eq!(paths.segments.len(), 6, "{:#?}", paths.segments);
    assert!(
        paths
            .segments
            .iter()
            .any(|s| (s.length() - 150.0).abs() < 1e-3 && (s.from.y - 99.5).abs() < 1e-3),
        "{:#?}",
        paths.segments
    );
    assert_eq!(paths.rectangles.len(), 2);
    assert!(paths.rectangles[0].stroked);
    assert!(!paths.rectangles[1].stroked);
    let r = paths.rectangles[0].bounds();
    assert!((r.origin.x - 50.0).abs() < 1e-3 && (r.origin.y - 110.0).abs() < 1e-3);
    assert!((r.size.width - 100.0).abs() < 1e-3 && (r.size.height - 40.0).abs() < 1e-3);
    assert_eq!(paths.curves.len(), 1);
    let c = paths.curves[0];
    assert!((c.origin.x - 20.0).abs() < 1e-3 && (c.origin.y - 160.0).abs() < 1e-3);
    assert!((c.size.width - 20.0).abs() < 1e-3 && (c.size.height - 20.0).abs() < 1e-3);
}

#[test]
fn paths_follow_the_matrix_page_rotation_and_forms() {
    let Some(engine) = engine() else { return };
    // The same line three ways: scaled by a matrix on the page, inside a form XObject that
    // the page moves, and on a page shown rotated by 90 degrees.
    let scaled = engine
        .open(pdf(
            "/MediaBox [0 0 400 200]",
            "q 2 0 0 2 0 0 cm 10 10 m 60 10 l S Q",
            &[],
        ))
        .unwrap();
    let paths = scaled.vector_paths(0).unwrap();
    assert!(
        close(&paths.segments[0], &segment(20.0, 180.0, 120.0, 180.0)),
        "{:?}",
        paths.segments
    );

    let form_content = "10 10 m 60 10 l S";
    let form = format!(
        "<< /Type /XObject /Subtype /Form /BBox [0 0 100 100] /Length {} >>\nstream\n{form_content}\nendstream",
        form_content.len()
    );
    let in_form = engine
        .open(pdf(
            "/MediaBox [0 0 400 200] /Resources << /XObject << /Fm1 5 0 R >> >>",
            "q 1 0 0 1 100 50 cm /Fm1 Do Q",
            &[&form],
        ))
        .unwrap();
    let paths = in_form.vector_paths(0).unwrap();
    assert!(
        close(&paths.segments[0], &segment(110.0, 140.0, 160.0, 140.0)),
        "{:?}",
        paths.segments
    );

    let rotated = engine
        .open(pdf(
            "/MediaBox [0 0 400 200] /Rotate 90",
            "10 10 m 60 10 l S",
            &[],
        ))
        .unwrap();
    // Shown rotated clockwise: the page's bottom left corner is the sheet's top left.
    let paths = rotated.vector_paths(0).unwrap();
    assert!(
        close(&paths.segments[0], &segment(10.0, 10.0, 10.0, 60.0)),
        "{:?}",
        paths.segments
    );
}

/// The corpus drawing: the border frame is there as long axis aligned lines, and reading the
/// paths is fast. The time is printed for the task report.
#[test]
fn test_drawing_1_paths() {
    let Some(engine) = engine() else { return };
    let doc = engine.open(corpus_drawing("test_drawing_1.pdf")).unwrap();
    // Load the page first, so the time is the path reading alone.
    doc.analyze_sheet(0).unwrap();
    let start = Instant::now();
    let paths = doc.vector_paths(0).unwrap();
    let elapsed = start.elapsed();
    eprintln!(
        "test_drawing_1: {} segments, {} rectangles, {} curves in {elapsed:?}",
        paths.segments.len(),
        paths.rectangles.len(),
        paths.curves.len()
    );
    assert!(!paths.truncated);
    let sheet = Rect::new(0.0, 0.0, 1584.0, 1224.0);
    let long_horizontal = paths
        .segments
        .iter()
        .filter(|s| (s.from.y - s.to.y).abs() < 0.01 && s.length() > 0.8 * sheet.size.width)
        .count();
    let long_vertical = paths
        .segments
        .iter()
        .filter(|s| (s.from.x - s.to.x).abs() < 0.01 && s.length() > 0.8 * sheet.size.height)
        .count();
    assert!(long_horizontal >= 2, "{long_horizontal}");
    assert!(long_vertical >= 2, "{long_vertical}");
    assert!(paths.segments.iter().all(|s| {
        [s.from, s.to]
            .iter()
            .all(|p| p.x >= -1.0 && p.x <= 1585.0 && p.y >= -1.0 && p.y <= 1225.0)
    }));
}

/// The corpus drawing has real text and nothing that looks like outlined glyphs.
#[test]
fn test_drawing_1_has_no_outlined_glyphs() {
    let Some(engine) = engine() else { return };
    let doc = engine.open(corpus_drawing("test_drawing_1.pdf")).unwrap();
    let analysis = doc.analyze_sheet(0).unwrap();
    assert_eq!(analysis.kind, SheetKind::VectorText);
    assert!(
        analysis.outline_contours < dimo_pdf::sheet_kind::MIN_OUTLINE_CONTOURS,
        "{analysis:#?}"
    );
}

/// A small filled closed shape with curves, about the size of a 10 pt digit.
fn glyph(content: &mut String, x: usize, y: usize) {
    writeln!(
        content,
        "{x} {y} m {x} {} {} {} {} {y} c {} {} {x} {} {x} {y} c h f",
        y + 8,
        x + 5,
        y + 8,
        x + 5,
        x + 5,
        y - 2,
        y - 2
    )
    .unwrap();
}

const STAMP: &str = "0 0 0 rg\nBT /F1 8 Tf 20 20 Td (EXPORTED FROM A CAD SYSTEM) Tj ET\n";

#[test]
fn outlined_callouts_next_to_a_little_text_are_vector_outlined() {
    let Some(engine) = engine() else { return };
    // A text stamp of 22 characters and 300 glyph shaped paths: the callouts are curves.
    let mut content = String::from(STAMP);
    for i in 0..300 {
        glyph(&mut content, 20 + (i % 50) * 7, 60 + (i / 50) * 20);
    }
    let page = "/MediaBox [0 0 400 200] /Resources << /Font << /F1 5 0 R >> >>";
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>";
    let doc = engine.open(pdf(page, &content, &[font])).unwrap();
    let analysis = doc.analyze_sheet(0).unwrap();
    assert_eq!(analysis.chars, 22, "{analysis:#?}");
    assert_eq!(analysis.outline_contours, 300, "{analysis:#?}");
    assert_eq!(analysis.kind, SheetKind::VectorOutlined);

    // The same stamp with arrow heads and thick lines instead: still a text sheet.
    let mut content = String::from(STAMP);
    for i in 0..300 {
        let (x, y) = (20 + (i % 50) * 7, 60 + (i / 50) * 20);
        writeln!(
            content,
            "{x} {y} m {} {} l {} {} l h f",
            x + 5,
            y + 1,
            x + 5,
            y - 1
        )
        .unwrap();
        writeln!(content, "{x} {} 5 1 re f", y + 5).unwrap();
    }
    let doc = engine.open(pdf(page, &content, &[font])).unwrap();
    let analysis = doc.analyze_sheet(0).unwrap();
    assert_eq!(analysis.outline_contours, 0, "{analysis:#?}");
    assert_eq!(analysis.kind, SheetKind::VectorText);
}
