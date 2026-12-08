//! The registry render (MF F2, D-23, T3.9, M3 decisions 15 and 17,
//! FR-EXP-11), on the report fixture of `dimo-report`.

#![allow(clippy::expect_used, clippy::unwrap_used)] // Test crate; rust.md allows it in tests.

#[path = "../../dimo-report/tests/common/fixture.rs"]
mod fixture;

use dimo_core::{Language, Timestamp};
use dimo_export::{
    BalloonMode, ExportError, ExportFormat, RenderOptions, Snapshot, Source, render,
};
use dimo_report::issue::IssueDefaults;

fn defaults() -> IssueDefaults {
    IssueDefaults {
        company_name: "Muster GmbH".into(),
        inspector: "Anna".into(),
        today: "2026-10-13".into(),
    }
}

#[test]
fn reports_and_lists_render_the_same_bytes_twice() {
    let snapshot = Snapshot {
        project: fixture::project(),
        modified: Timestamp::parse("2026-10-13T08:00:00Z").unwrap(),
        drawing: None,
        template: None,
    }
    .printed(ExportFormat::CheckSheetPdf, &defaults());
    let source = snapshot.source();
    for format in ExportFormat::ALL {
        let options = RenderOptions {
            format,
            language: Language::De,
            balloons: BalloonMode::PageContent,
            blank_columns: 4,
        };
        if format.needs_drawing() {
            assert!(matches!(
                render(&source, options, None),
                Err(ExportError::NoPdfEngine)
            ));
            continue;
        }
        let first = render(&source, options, None).unwrap();
        assert_eq!(first, render(&source, options, None).unwrap(), "{format:?}");
        assert!(first.len() > 100, "{format:?}");
    }
}

/// A drawing from a photo (R.19, R.21): lists and reports render as for a PDF, byte identical
/// twice, and name the original image and its fingerprint; the ballooned PDF needs the PDF
/// engine like any other (rendered in `tests/image_drawing.rs`).
#[test]
fn image_drawings_export_like_pdf_drawings() {
    let mut project = fixture::project();
    let revision = project.current_revision;
    for r in &mut project.revisions {
        if r.id == revision {
            r.source = dimo_core::DrawingSource::Image {
                format: dimo_core::ImageFormat::Jpeg,
                pages: vec![dimo_core::ImageEdit::default(); r.sheets.len()],
            };
            r.file_name = "photo.jpg".into();
        }
    }
    let sha256 = project.current_revision().unwrap().sha256.to_hex();
    let model = dimo_report::ReportModel::build(
        &project,
        &dimo_report::ReportOptions {
            kind: dimo_core::ReportKind::InspectionReport,
            language: Language::En,
            blank_columns: 4,
            fallback_date: None,
        },
    )
    .unwrap();
    assert_eq!(model.header.drawing_file, "photo.jpg");
    assert_eq!(model.header.sha256, sha256);
    let modified = Timestamp::parse("2026-10-13T08:00:00Z").unwrap();
    let source = Source {
        project: &project,
        modified: &modified,
        drawing: Some(b"\xFF\xD8\xFF"),
    };
    for format in ExportFormat::ALL {
        let options = RenderOptions {
            format,
            language: Language::En,
            balloons: BalloonMode::PageContent,
            blank_columns: 4,
        };
        if format.needs_drawing() {
            assert!(matches!(
                render(&source, options, None),
                Err(ExportError::NoPdfEngine)
            ));
            continue;
        }
        let first = render(&source, options, None).unwrap();
        assert_eq!(first, render(&source, options, None).unwrap(), "{format:?}");
    }
}
