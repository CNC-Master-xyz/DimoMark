//! The export run (MF D.4): what is stored before the snapshot, what the sink sees, and when an
//! issued report is recorded (D-23, T3.9, M3 decisions 15 and 17, FR-EXP-11). Runs on the report
//! fixture of `dimo-report` with an in-memory sink, without PDFium.

#![allow(clippy::expect_used, clippy::unwrap_used)] // Test crate; rust.md allows it in tests.

#[path = "../../dimo-report/tests/common/fixture.rs"]
mod fixture;

use dimo_core::{
    Command, FixedEnvironment, Language, ReportInfo, ReportInfoField, Sha256Hex, Timestamp,
};
use dimo_export::{
    BalloonMode, BeginError, Cancelled, ExportFormat, ProduceError, Recorded, RenderOptions, Sink,
    Snapshot, Step, Stored, begin, produce,
};
use dimo_io::project::{ProjectFile, ProjectSession, sha256};
use dimo_report::issue::IssueDefaults;

fn defaults() -> IssueDefaults {
    IssueDefaults {
        company_name: "Muster GmbH".into(),
        inspector: "Anna".into(),
        today: "2026-10-13".into(),
    }
}

/// An open project without a file and without a report date.
fn session() -> (ProjectSession, FixedEnvironment) {
    let mut project = fixture::project();
    project.report_info = ReportInfo {
        report_number: "IR-7".into(),
        ..ReportInfo::default()
    };
    let created = Timestamp::parse("2026-10-01T08:00:00Z").unwrap();
    let session = ProjectSession::from_file(ProjectFile::new(project, created), None);
    let mut env = FixedEnvironment::new();
    env.set_user("tester");
    env.set_time(Timestamp::parse("2026-10-13T09:00:00Z").unwrap());
    (session, env)
}

fn options(format: ExportFormat) -> RenderOptions {
    RenderOptions {
        format,
        language: Language::En,
        balloons: BalloonMode::PageContent,
        blank_columns: 4,
    }
}

/// Collects the steps and the file; stops before `stop_at`, refuses the write if `full`.
#[derive(Default)]
struct Memory {
    steps: Vec<Step>,
    file: Option<Vec<u8>>,
    stop_at: Option<Step>,
    full: bool,
}

impl Sink for Memory {
    type Error = &'static str;

    fn step(&mut self, step: Step) -> Result<(), Cancelled> {
        if self.stop_at == Some(step) {
            return Err(Cancelled);
        }
        self.steps.push(step);
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        if self.full {
            return Err("disk full");
        }
        self.file = Some(bytes.to_vec());
        Ok(())
    }
}

#[test]
fn a_list_exported_as_issued_locks_before_the_snapshot() {
    let (mut session, mut env) = session();
    let plain = begin(
        &mut session,
        &mut env,
        ExportFormat::Csv,
        false,
        &defaults(),
    )
    .unwrap();
    assert!(plain.stored.is_none() && plain.pending.is_none());
    assert!(!plain.snapshot.project.is_numbering_locked());
    assert_eq!(session.change_stamp(), 0, "nothing stored");

    let issued = begin(&mut session, &mut env, ExportFormat::Csv, true, &defaults()).unwrap();
    assert!(matches!(&issued.stored, Some(Stored::NumberingLock(patch)) if !patch.is_empty()));
    assert!(issued.pending.is_none(), "only reports are recorded");
    assert!(issued.snapshot.project.is_numbering_locked());
    assert!(session.project().is_numbering_locked());

    // Already locked: the step runs again and changes nothing.
    let again = begin(
        &mut session,
        &mut env,
        ExportFormat::Xlsx,
        true,
        &defaults(),
    )
    .unwrap();
    assert!(matches!(&again.stored, Some(Stored::NumberingLock(patch)) if patch.is_empty()));
}

#[test]
fn a_report_stores_its_date_once_and_prints_it_from_then_on() {
    let (mut session, mut env) = session();
    let format = ExportFormat::CheckSheetPdf;
    // What a reader prints today, storing nothing.
    let preview = Snapshot::of_session(&session, false)
        .unwrap()
        .printed(format, &defaults());
    assert_eq!(preview.project.report_info.report_date, "2026-10-13");
    assert_eq!(session.project().report_info.report_date, "");

    let first = begin(&mut session, &mut env, format, false, &defaults()).unwrap();
    assert!(matches!(&first.stored, Some(Stored::ReportDate(patch)) if !patch.is_empty()));
    assert!(first.pending.is_none());
    assert_eq!(session.project().report_info.report_date, "2026-10-13");
    assert_eq!(first.snapshot.project.report_info.company_name, "");

    // Another day: the stored date is printed and nothing is stored.
    let later = IssueDefaults {
        today: "2026-11-02".into(),
        ..defaults()
    };
    let second = begin(&mut session, &mut env, format, false, &later).unwrap();
    assert!(second.stored.is_none());
    assert_eq!(
        second.snapshot.project.report_info.report_date,
        "2026-10-13"
    );

    // The preview before and the two exports print the same file (FR-EXP-11). Only the time
    // of the last change differs, and reports print the report date, not that time.
    let bytes = |snapshot: &Snapshot| {
        let mut sink = Memory::default();
        produce(snapshot, options(format), None, &mut sink).unwrap();
        sink.file.unwrap()
    };
    assert_eq!(bytes(&first.snapshot), bytes(&second.snapshot));
    assert_eq!(bytes(&preview), bytes(&first.snapshot));
}

#[test]
fn the_sink_hears_every_step_and_nothing_is_written_when_it_stops() {
    let (mut session, mut env) = session();
    let format = ExportFormat::InspectionReportXlsx;
    let begun = begin(&mut session, &mut env, format, false, &defaults()).unwrap();

    let mut sink = Memory::default();
    let hash = produce(&begun.snapshot, options(format), None, &mut sink).unwrap();
    assert_eq!(sink.steps, [Step::Building, Step::Rendering, Step::Writing]);
    assert_eq!(
        hash,
        sha256(sink.file.as_deref().unwrap()),
        "the hash of the file"
    );
    assert!(Step::Building.fraction() < Step::Rendering.fraction());
    assert!(Step::Rendering.fraction() < Step::Writing.fraction());

    for stop_at in [Step::Building, Step::Rendering, Step::Writing] {
        let mut sink = Memory {
            stop_at: Some(stop_at),
            ..Memory::default()
        };
        let stopped = produce(&begun.snapshot, options(format), None, &mut sink);
        assert!(
            matches!(stopped, Err(ProduceError::Cancelled)),
            "{stop_at:?}"
        );
        assert!(sink.file.is_none(), "{stop_at:?}");
    }

    let mut sink = Memory {
        full: true,
        ..Memory::default()
    };
    let failed = produce(&begun.snapshot, options(format), None, &mut sink);
    assert!(matches!(failed, Err(ProduceError::Write("disk full"))));
}

/// A.23: the forms cannot be recorded in a schema 5 project, so an issued form export is refused
/// before anything is stored; a copy of a form runs like a report and stores its date.
#[test]
fn a_form_is_never_issued_and_its_copy_runs_like_a_report() {
    let (mut session, mut env) = session();
    for format in [
        ExportFormat::FirstArticlePdf,
        ExportFormat::FirstArticleXlsx,
        ExportFormat::InitialSamplePdf,
        ExportFormat::InitialSampleXlsx,
    ] {
        let refused = begin(&mut session, &mut env, format, true, &defaults());
        assert!(
            matches!(refused, Err(BeginError::NotIssuable(f)) if f == format),
            "{format:?}"
        );
        assert_eq!(session.change_stamp(), 0, "{format:?}: nothing stored");
        assert!(!session.project().is_numbering_locked(), "{format:?}");
        assert!(session.project().issued_reports.is_empty(), "{format:?}");
    }

    let format = ExportFormat::InitialSampleXlsx;
    let begun = begin(&mut session, &mut env, format, false, &defaults()).unwrap();
    assert!(matches!(&begun.stored, Some(Stored::ReportDate(patch)) if !patch.is_empty()));
    assert!(begun.pending.is_none());
    let mut sink = Memory::default();
    produce(&begun.snapshot, options(format), None, &mut sink).unwrap();
    assert_eq!(sink.steps, [Step::Building, Step::Rendering, Step::Writing]);
    assert!(sink.file.is_some_and(|f| f.starts_with(b"PK")));
}

#[test]
fn an_export_that_needs_a_missing_drawing_stores_nothing() {
    // The fixture project holds no drawing file.
    let (mut session, mut env) = session();
    let refused = begin(
        &mut session,
        &mut env,
        ExportFormat::BalloonedPdf,
        true,
        &defaults(),
    );
    assert!(matches!(refused, Err(BeginError::MissingDrawing(_))));
    assert!(
        !session.project().is_numbering_locked(),
        "no lock was stored"
    );
    assert_eq!(session.change_stamp(), 0);
    assert_eq!(
        Snapshot::of_session(&session, true),
        Err(dimo_export::MissingDrawing)
    );
    let file = ProjectFile::new(
        session.project().clone(),
        Timestamp::parse("2026-10-01T08:00:00Z").unwrap(),
    );
    assert_eq!(
        Snapshot::of_file(&file, true),
        Err(dimo_export::MissingDrawing)
    );

    // With a drawing but without the PDF engine the render refuses and nothing is written.
    let snapshot = Snapshot {
        drawing: Some(b"%PDF-1.7 stand-in".to_vec()),
        ..Snapshot::of_session(&session, false).unwrap()
    };
    let mut sink = Memory::default();
    let refused = produce(
        &snapshot,
        options(ExportFormat::BalloonedPdf),
        None,
        &mut sink,
    );
    assert!(matches!(
        refused,
        Err(ProduceError::Export(dimo_export::ExportError::NoPdfEngine))
    ));
    assert!(sink.file.is_none());
}

#[test]
fn an_issued_report_is_recorded_after_the_write_in_one_undo_step() {
    let (mut session, mut env) = session();
    let format = ExportFormat::InspectionReportPdf;
    let before = session.project().clone();

    let begun = begin(&mut session, &mut env, format, true, &defaults()).unwrap();
    assert!(begun.stored.is_none(), "nothing changes before the write");
    assert_eq!(*session.project(), before);
    let pending = begun.pending.expect("an issued report is recorded later");
    assert_eq!(pending.printed().company_name, "Muster GmbH");
    assert_eq!(pending.printed().inspected_by, "Anna");
    assert_eq!(pending.printed().report_date, "2026-10-13");
    assert_eq!(pending.printed().report_number, "IR-7", "set fields stay");
    assert_eq!(begun.snapshot.project.report_info, *pending.printed());

    let mut sink = Memory::default();
    let hash = produce(&begun.snapshot, options(format), None, &mut sink).unwrap();
    let recorded = pending.record(&mut session, &mut env, hash).unwrap();
    assert!(matches!(&recorded, Recorded::Done(patch) if !patch.is_empty()));
    let project = session.project();
    assert!(project.is_numbering_locked());
    assert_eq!(project.report_info, *pending.printed());
    assert_eq!(project.issued_reports.len(), 1);
    assert_eq!(project.issued_reports[0].output_sha256, hash);
    assert_eq!(
        project.issued_reports[0].template.id,
        dimo_export::REPORT_TEMPLATE
    );

    // One undo removes the lock, the filled info and the record together.
    session.undo(&mut env).unwrap();
    assert_eq!(*session.project(), before);
}

#[test]
fn a_project_that_changed_after_the_snapshot_is_not_recorded() {
    let (mut session, mut env) = session();
    let format = ExportFormat::CheckSheetPdf;
    let begun = begin(&mut session, &mut env, format, true, &defaults()).unwrap();
    let pending = begun.pending.unwrap();
    session
        .execute(
            Command::UpdateReportInfo {
                values: vec![ReportInfoField::Remarks("changed".into())],
            },
            &mut env,
        )
        .unwrap();
    let changed = session.project().clone();
    let hash = Sha256Hex::of(b"the written file");
    let recorded = pending.record(&mut session, &mut env, hash).unwrap();
    assert_eq!(recorded, Recorded::ProjectChanged);
    assert_eq!(*session.project(), changed);

    // Also after an undo back to the same content: the file was written from another state
    // of the history, and telling them apart by content would cost a full compare.
    session.undo(&mut env).unwrap();
    let recorded = pending.record(&mut session, &mut env, hash).unwrap();
    assert_eq!(recorded, Recorded::ProjectChanged);
}

#[test]
fn a_saved_file_prints_like_the_open_project() {
    let (session, _) = session();
    let file = ProjectFile::new(
        session.project().clone(),
        Timestamp::parse("2026-10-01T08:00:00Z").unwrap(),
    );
    let format = ExportFormat::InspectionReportPdf;
    let from_file = Snapshot::of_file(&file, false)
        .unwrap()
        .printed(format, &defaults());
    let from_session = Snapshot::of_session(&session, false)
        .unwrap()
        .printed(format, &defaults());
    assert_eq!(from_file, from_session);
    assert_eq!(from_file.modified.as_str(), "2026-10-01T08:00:00Z");
}

/// A user template set in place of the bundled one (FR-EXP-07): the snapshot carries it, the
/// file is rendered with it and an issued report records its id and version.
#[test]
fn a_report_of_a_user_template_is_rendered_and_recorded_with_it() {
    let (mut session, mut env) = session();
    let format = ExportFormat::InspectionReportXlsx;
    let bundled = dimo_report::TemplateSet::bundled("dimo-default").unwrap();
    let files = bundled.files().iter().map(|(path, bytes)| {
        let bytes = if path == "template.toml" {
            String::from_utf8(bytes.clone())
                .unwrap()
                .replace("id = \"dimo-default\"", "id = \"acme-copy\"")
                .replace("version = 1", "version = 7")
                .into_bytes()
        } else {
            bytes.clone()
        };
        (path.clone(), bytes)
    });
    let user = dimo_report::TemplateSet::from_user_files(files).unwrap();

    let begun = begin(&mut session, &mut env, format, true, &defaults()).unwrap();
    let pending = begun.pending.unwrap().with_template(&user);
    let snapshot = begun.snapshot.with_template(Some(user.clone()));
    let (mut with_user, mut without) = (Memory::default(), Memory::default());
    let hash = produce(&snapshot, options(format), None, &mut with_user).unwrap();
    produce(
        &snapshot.clone().with_template(None),
        options(format),
        None,
        &mut without,
    )
    .unwrap();
    // The workbook is built from the labels of the set, which are the default ones here.
    assert_eq!(with_user.file, without.file);
    let mut again = Memory::default();
    assert_eq!(
        produce(&snapshot, options(format), None, &mut again).unwrap(),
        hash
    );

    pending.record(&mut session, &mut env, hash).unwrap();
    let issued = &session.project().issued_reports;
    assert_eq!(
        (issued[0].template.id.as_str(), issued[0].template.version),
        ("acme-copy", 7)
    );

    // The Typst files of the set decide the PDF: a set with its own heading gives other bytes
    // than the bundled one, so a build that ignored the template would fail here.
    let doc = "[[documents]]\nname = \"inspection-report\"\nmain = \"main.typ\"\n";
    let heading = dimo_report::TemplateSet::from_user_files([
        (
            "template.toml".to_owned(),
            format!("id = \"heading\"\nversion = 1\n{doc}").into_bytes(),
        ),
        ("main.typ".to_owned(), b"= Acme inspection form".to_vec()),
    ])
    .unwrap();
    let pdf = ExportFormat::InspectionReportPdf;
    let plain = Snapshot::of_session(&session, false).unwrap();
    let (mut own_pdf, mut bundled_pdf) = (Memory::default(), Memory::default());
    produce(
        &plain.clone().with_template(Some(heading)),
        options(pdf),
        None,
        &mut own_pdf,
    )
    .unwrap();
    produce(&plain, options(pdf), None, &mut bundled_pdf).unwrap();
    assert!(
        own_pdf
            .file
            .as_deref()
            .is_some_and(|bytes| bytes.starts_with(b"%PDF"))
    );
    assert_ne!(own_pdf.file, bundled_pdf.file);

    // A set without the document is refused with a report error, nothing is written.
    let doc = "[[documents]]\nname = \"check-sheet\"\nmain = \"main.typ\"\n";
    let only_check = dimo_report::TemplateSet::from_user_files([
        (
            "template.toml".to_owned(),
            format!("id = \"only-check\"\nversion = 1\n{doc}").into_bytes(),
        ),
        ("main.typ".to_owned(), b"= x".to_vec()),
    ])
    .unwrap();
    let snapshot = Snapshot::of_session(&session, false)
        .unwrap()
        .with_template(Some(only_check));
    let mut sink = Memory::default();
    let refused = produce(
        &snapshot,
        options(ExportFormat::InspectionReportPdf),
        None,
        &mut sink,
    );
    assert!(matches!(
        refused,
        Err(ProduceError::Export(dimo_export::ExportError::Report(
            dimo_report::ReportError::UnknownDocument { .. }
        )))
    ));
    assert!(sink.file.is_none());
}
