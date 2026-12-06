//! Text of the rendered first article forms and initial sample report, extracted with PDFium
//! (FR-EXP-02, FR-EXP-03, D-31). Lives with the CLI for the same reason as `report_text.rs`:
//! `dimo-report` may not depend on `dimo-pdf`.
//!
//! Each snapshot lists the text lines of every page, top to bottom, runs left to right.
//!
//! Skips without PDFium, fails instead with `CI=true` or `DIMO_REQUIRE_PDFIUM=1`.

// Test code (rust.md): unwrap and expect are fine, and the skip message must reach the output.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]

#[path = "../../dimo-report/tests/common/fixture.rs"]
mod fixture;

use std::fmt::Write as _;

use dimo_core::{Language, Project};
use dimo_pdf::{PdfEngine, PdfError, TextRun};
use dimo_report::{FormKind, FormModel, FormOptions, TemplateSet, render_form};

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

/// Text runs grouped into lines: runs whose vertical centers are within 2 units form a line.
fn lines(runs: &[TextRun]) -> Vec<String> {
    let mut runs: Vec<&TextRun> = runs.iter().filter(|r| !r.text.trim().is_empty()).collect();
    let center = |r: &TextRun| r.bbox.origin.y + r.bbox.size.height / 2.0;
    runs.sort_by(|a, b| center(a).total_cmp(&center(b)));
    let mut groups: Vec<Vec<&TextRun>> = Vec::new();
    for run in runs {
        match groups.last_mut() {
            Some(group) if (center(run) - center(group[0])).abs() < 2.0 => group.push(run),
            _ => groups.push(vec![run]),
        }
    }
    groups
        .into_iter()
        .map(|mut group| {
            group.sort_by(|a, b| a.bbox.origin.x.total_cmp(&b.bbox.origin.x));
            group
                .iter()
                .map(|r| r.text.trim())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

fn pdf_text(engine: &PdfEngine, pdf: Vec<u8>) -> String {
    let doc = engine.open(pdf).unwrap();
    let mut text = String::new();
    for sheet in 0..doc.sheet_count() {
        let _ = writeln!(text, "--- page {} ---", sheet + 1);
        for line in lines(&doc.text_runs(sheet).unwrap()) {
            let _ = writeln!(text, "{line}");
        }
    }
    text
}

fn render(project: &Project, kind: FormKind, language: Language) -> Vec<u8> {
    let set = TemplateSet::bundled("dimo-default").unwrap();
    let model = FormModel::build(project, &FormOptions::new(kind, language)).unwrap();
    render_form(&set, &model).unwrap()
}

/// Text of each page separately.
fn pages(text: &str) -> Vec<&str> {
    text.split("--- page ").skip(1).collect()
}

#[test]
fn form_text_snapshots() {
    let Some(engine) = engine() else { return };
    let project = fixture::with_drawing_details(fixture::project());
    for (kind, name) in [
        (FormKind::FirstArticle, "first_article"),
        (FormKind::InitialSample, "initial_sample"),
    ] {
        for language in [Language::En, Language::De] {
            let text = pdf_text(&engine, render(&project, kind, language));
            insta::assert_snapshot!(format!("{name}_{}", language.code()), text);
        }
    }
}

/// 300 rows by 3 samples: every page carries the page header with page x of y, and every page
/// with characteristic rows starts them below a repeated table header.
#[test]
fn large_forms_repeat_page_and_table_headers() {
    let Some(engine) = engine() else { return };
    let project = fixture::large(300, 3);
    for kind in [FormKind::FirstArticle, FormKind::InitialSample] {
        let text = pdf_text(&engine, render(&project, kind, Language::En));
        let pages = pages(&text);
        let count = pages.len();
        assert!(count >= 10, "{kind:?}: {count} pages");
        for (i, page) in pages.iter().enumerate() {
            assert!(
                page.contains(&format!("{} of {count}", i + 1)),
                "{kind:?} page {}: {page}",
                i + 1
            );
            assert!(page.contains("BR-2041"), "{kind:?} page {}", i + 1);
            if page.contains("±0.05") {
                assert!(
                    page.contains("Nominal"),
                    "{kind:?} page {} has rows without the table header: {page}",
                    i + 1
                );
            }
        }
    }
}
