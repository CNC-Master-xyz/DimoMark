//! The demo drawing and the sample project (A.7, R.7, NFR-UX-02, rule 11).
//!
//! The sample project is built from code: building it twice gives identical project bytes, its
//! exports are byte identical when exported again, and the issued report it records is the file
//! this app renders. These tests need no PDFium. The tests that open the demo drawing and the
//! sample in an app session need it; they skip without it and fail instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

// Test code (rust.md): unwrap is fine, and the skip message must reach the output.
#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::sync::Arc;

use dimo_core::truth::TruthFile;
use dimo_core::{
    Command, GuideStep, Language, LockReason, Origin, OverallVerdict, ReportFormat, ReportKind,
    ToleranceRule, guide_progress, measurement_state,
};
use dimo_desktop::demo::{DEMO_DRAWING, DEMO_FILE_NAME, SAMPLE_FILE_NAME, build_sample, demo_hash};
use dimo_desktop::session::{AppSession, Autosave};
use dimo_export::{BalloonMode, ExportFormat, RenderOptions, Snapshot};
use dimo_io::project::{ProjectFile, sha256};
use dimo_pdf::tiles::{TileConfig, TileService};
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

fn truth() -> TruthFile {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../corpus/truth/test_drawing_1.truth.json");
    TruthFile::from_json_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn options(format: ExportFormat, language: Language) -> RenderOptions {
    RenderOptions {
        format,
        language,
        balloons: BalloonMode::PageContent,
        blank_columns: dimo_report::DEFAULT_BLANK_COLUMNS,
    }
}

#[test]
fn building_twice_gives_identical_project_bytes() {
    let first = build_sample().unwrap();
    let second = build_sample().unwrap();
    assert_eq!(first, second);
    let bytes = first.to_zip().unwrap();
    assert_eq!(bytes, second.to_zip().unwrap());
    // The bytes are a project file that loads to the same content, without a migration.
    let loaded = ProjectFile::from_zip(&bytes).unwrap();
    assert_eq!(loaded.migrated_from(), None);
    assert_eq!(loaded.file, first);
}

#[test]
fn the_sample_is_a_finished_project_on_the_demo_drawing() {
    let file = build_sample().unwrap();
    let project = &file.project;
    let truth = truth();
    let revision = project.current_revision().unwrap();
    assert_eq!(revision.sha256, demo_hash());
    assert_eq!(revision.file_name, SAMPLE_FILE_NAME);
    assert_eq!(file.drawing(&demo_hash()), Some(DEMO_DRAWING));

    // A balloon on every callout of the truth file, numbered 1 to n in truth order.
    assert_eq!(project.characteristics.len(), truth.characteristics.len());
    assert_eq!(project.balloons.len(), truth.characteristics.len());
    for (index, (c, t)) in project
        .characteristics
        .iter()
        .zip(&truth.characteristics)
        .enumerate()
    {
        assert_eq!(c.number.to_string(), (index + 1).to_string(), "{}", t.id);
        assert_eq!(c.requirement_text, t.requirement_text, "{}", t.id);
        assert_eq!(c.kind, t.kind, "{}", t.id);
        assert_eq!(c.nominal, t.nominal, "{}", t.id);
        assert_eq!(c.fit, t.fit, "{}", t.id);
        assert_eq!(c.origin, Origin::BoxSelect);
        assert_eq!(c.sources[0].region, t.region, "{}", t.id);
        // Limits written on the drawing never depend on a table: they are the truth's.
        if t.tolerance_rule == Some(ToleranceRule::Explicit) {
            assert_eq!(c.upper_limit, t.upper_limit, "{}", t.id);
            assert_eq!(c.lower_limit, t.lower_limit, "{}", t.id);
            assert!(c.derivation.is_some(), "{}", t.id);
        }
        // A fit has limits only when its table ships (D-43); then they are the truth's.
        if t.tolerance_rule == Some(ToleranceRule::Fit) && c.upper_limit.is_some() {
            assert_eq!(c.upper_limit, t.upper_limit, "{}", t.id);
            assert_eq!(c.lower_limit, t.lower_limit, "{}", t.id);
        }
    }
    let size = revision.sheets[0].size;
    for balloon in &project.balloons {
        let p = balloon.position;
        assert!(p.x > 0.0 && p.x < size.width && p.y > 0.0 && p.y < size.height);
    }

    // Two parts, every characteristic measured on both, one value out of tolerance.
    assert_eq!(project.samples.len(), 2);
    assert_eq!(project.results.len(), 2 * truth.characteristics.len());
    let state = measurement_state(project);
    assert_eq!(state.verdict, OverallVerdict::Fail);
    assert_eq!(state.counts.fail, 1);
    assert_eq!(state.counts.missing, 0);

    // One issued inspection report, which locked the numbering.
    assert_eq!(project.issued_reports.len(), 1);
    let issued = &project.issued_reports[0];
    assert_eq!(issued.kind, ReportKind::InspectionReport);
    assert_eq!(issued.format, ReportFormat::Pdf);
    assert_eq!(issued.drawing_sha256, demo_hash());
    assert_eq!(
        project.numbering.lock.as_ref().map(|l| l.reason),
        Some(LockReason::IssuedReport)
    );
    assert_eq!(project.report_info.report_date, "2026-11-02");
    assert!(file.audit.len() > 1);

    // The guided example counts the steps the sample holds; nothing was placed by hand.
    let progress = guide_progress(Some(project), &demo_hash());
    assert!(progress.on_demo);
    let open: Vec<GuideStep> = progress
        .steps
        .iter()
        .filter(|s| !s.done)
        .map(|s| s.step)
        .collect();
    assert_eq!(open, [GuideStep::PlaceBalloon]);
}

/// R.7 acceptance and FR-EXP-11: exporting the sample again gives byte identical files, and
/// the issued report it records is exactly the inspection report this app renders.
#[test]
fn exports_of_the_sample_are_byte_identical_when_exported_again() {
    let file = build_sample().unwrap();
    let snapshot = Snapshot::of_file(&file, false).unwrap();
    // A second build, saved and loaded, as a user who saved the sample and opened it again.
    let reopened = ProjectFile::from_zip(&build_sample().unwrap().to_zip().unwrap())
        .unwrap()
        .file;
    let again = Snapshot::of_file(&reopened, false).unwrap();
    for format in ExportFormat::ALL {
        if format.needs_drawing() {
            continue; // The ballooned PDF needs PDFium, see below.
        }
        for language in [Language::En, Language::De] {
            let first =
                dimo_export::render(&snapshot.source(), options(format, language), None).unwrap();
            let second =
                dimo_export::render(&again.source(), options(format, language), None).unwrap();
            assert_eq!(first, second, "{format:?} {language:?}");
            assert!(first.len() > 100);
        }
    }
    let report = dimo_export::render(
        &snapshot.source(),
        options(ExportFormat::InspectionReportPdf, Language::En),
        None,
    )
    .unwrap();
    assert_eq!(
        sha256(&report),
        file.project.issued_reports[0].output_sha256
    );
}

#[test]
fn the_ballooned_pdf_of_the_sample_is_byte_identical_when_exported_again() {
    let Some(engine) = engine() else { return };
    let render = || {
        let file = build_sample().unwrap();
        let snapshot = Snapshot::of_file(&file, true).unwrap();
        dimo_export::render(
            &snapshot.source(),
            options(ExportFormat::BalloonedPdf, Language::En),
            Some(&engine),
        )
        .unwrap()
    };
    let first = render();
    assert!(first.starts_with(b"%PDF"));
    assert_eq!(first, render());
}

fn files_in(dir: &std::path::Path) -> Vec<String> {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = listing
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Start screen "Open demo drawing" and "Open sample project": both open as unsaved projects
/// that are not modified, need no file of the user and leave nothing behind when closed.
#[test]
fn demo_and_sample_open_as_unsaved_projects() {
    let Some(engine) = engine() else { return };
    let tiles = Arc::new(TileService::new(engine, TileConfig::default()));
    let dir = tempfile::tempdir().unwrap();
    let autosave = dir.path().join("autosave");
    let mut session = AppSession::new(Some(autosave.clone()));
    session.set_user_name("Anna");

    // The demo drawing: a new, empty project.
    let loaded = session
        .create_from_drawing_bytes(&tiles, DEMO_DRAWING.to_vec(), DEMO_FILE_NAME, false)
        .unwrap();
    let snapshot = loaded.snapshot.unwrap();
    assert_eq!(snapshot.drawing.name, DEMO_FILE_NAME);
    assert_eq!(snapshot.project.characteristics.len(), 0);
    assert!(!snapshot.status.modified);
    assert_eq!(snapshot.status.file_name, None);
    assert_eq!(session.suggested_file_name(), "demo-drawing.dimo");
    let demo_sheets = snapshot.project.revisions[0].sheets.clone();
    let progress = guide_progress(session.project(), &demo_hash());
    assert!(progress.on_demo);
    assert!(progress.steps[0].done && !progress.steps[1].done);

    // The sample project replaces it: finished, not modified, nothing to undo, no file.
    let loaded = session
        .open_unsaved_file(&tiles, build_sample().unwrap(), false)
        .unwrap();
    let snapshot = loaded.snapshot.unwrap();
    assert_eq!(snapshot.project, build_sample().unwrap().project);
    assert!(!snapshot.status.modified);
    assert!(!snapshot.status.can_undo);
    assert_eq!(snapshot.status.file_name, None);
    assert_eq!(snapshot.status.autosave, Autosave::Clean);
    assert!(!session.has_file());
    assert_eq!(session.suggested_file_name(), "sample-project.dimo");
    assert_eq!(files_in(&autosave).len(), 2, "the base file and its lock");
    // The sheets the sample takes from the truth file are the sheets PDFium reads.
    let sample_sheets = &snapshot.project.revisions[0].sheets;
    assert_eq!(sample_sheets.len(), demo_sheets.len());
    for (a, b) in sample_sheets.iter().zip(&demo_sheets) {
        assert_eq!((a.index, a.size, a.kind), (b.index, b.size, b.kind));
    }

    // Changes are journaled like those of any new project and can be undone.
    let patched = session.execute(Command::UnlockNumbering).unwrap();
    assert_eq!(patched.status.autosave, Autosave::Journaled);
    assert!(patched.status.modified);
    session.undo().unwrap();

    // Save as makes it a project of the user; the copy leaves the autosave folder.
    let path = dir.path().join("mine.dimo");
    session.save_as(&path).unwrap();
    assert_eq!(files_in(&autosave), Vec::<String>::new());
    let saved = ProjectFile::load(&path).unwrap().file;
    assert_eq!(saved.project.characteristics.len(), 24);

    // Opened again and closed untouched, nothing stays in the autosave folder.
    session
        .open_unsaved_file(&tiles, build_sample().unwrap(), false)
        .unwrap();
    session.close(false).unwrap();
    assert_eq!(files_in(&autosave), Vec::<String>::new());
}
