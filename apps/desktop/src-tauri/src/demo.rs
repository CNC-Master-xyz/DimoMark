//! The demo drawing, the sample project and the guided example (A.7, R.7, R.8, NFR-UX-02).
//!
//! The demo drawing is `corpus/drawings/test_drawing_1.pdf`, the owner's own drawing (ADR 0011).
//! It is compiled into the app from the corpus folder, so it is there in every build and
//! installer, offline, and nothing has to find a file at run time.
//!
//! The sample project is not a file in the repository. [`build_sample`] builds it from the
//! corpus truth file of the demo drawing through the same steps a user takes: the callouts are
//! read by the tolerance engine and accepted as proposals, two parts are added and measured, and
//! an inspection report is exported as issued. IDs and times come from a fixed environment, so
//! every build of one app version gives the same project, byte for byte (rule 11). The limits
//! are what this build derives: a fit gets limits only when its table ships (D-43).
//!
//! Opening the demo drawing or the sample project never touches a file of the user: both open
//! as unsaved projects that ask for a place at the first save.

use dimo_core::truth::{TruthCharacteristic, TruthError, TruthFile};
use dimo_core::{
    BalloonPlacement, Command, DimensionRole, DrawingSource, FixedEnvironment, GuideProgress,
    Language, Origin, Point, ProjectInfo, Proposal, ReportInfoField, ResultEntry, ResultType,
    SampleField, Sha256Hex, Size, SourceRegion, TextSource, Timestamp,
};
use dimo_detect::{ToleranceEngine, read_callout};
use dimo_export::{BalloonMode, ExportFormat, Recorded, RenderOptions};
use dimo_io::project::{
    CreateOptions, ProjectError, ProjectFile, ProjectSession, SheetInfo, import_drawing, sha256,
};
use dimo_report::issue::{IssueDefaults, initial_report_info};
use dimo_tolerance::Measures;
use tauri::{AppHandle, Manager};

use crate::ipc::{CommandError, InternalReason, tile_service};
use crate::project::{SessionState, emit, with_session};
use crate::tiles::TileState;

/// The demo drawing file.
pub const DEMO_DRAWING: &[u8] = include_bytes!("../../../../corpus/drawings/test_drawing_1.pdf");

/// The corpus truth of the demo drawing: callout texts and their regions.
pub(crate) const DEMO_TRUTH: &str =
    include_str!("../../../../corpus/truth/test_drawing_1.truth.json");

/// File name of the demo drawing in a project; the suggested project file name follows it.
pub const DEMO_FILE_NAME: &str = "demo-drawing.pdf";

/// File name of the drawing in the sample project.
pub const SAMPLE_FILE_NAME: &str = "sample-project.pdf";

/// Company and inspector of the sample project, invented.
const SAMPLE_COMPANY: &str = "Example Machining";
const SAMPLE_INSPECTOR: &str = "A. Example";
/// The day the sample parts were measured and the report issued.
const SAMPLE_DATE: &str = "2026-11-02";

/// Invented measured values of the two sample parts, by truth ID. Plausible for the part; one
/// value of the second part is outside its tolerance, so the sample shows a failed result.
const SAMPLE_RESULTS: [(&str, &str, &str); 24] = [
    ("c01", "7.895", "7.901"),
    ("c02", "7.980", "7.978"),
    ("c03", "30.008", "30.012"),
    ("c04", "7.996", "7.995"),
    ("c05", "15.006", "15.010"),
    ("c06", "7.941", "7.948"),
    ("c07", "99.72", "99.65"),
    ("c08", "50.02", "49.97"),
    ("c09", "90.0", "90.1"),
    ("c10", "89.95", "89.96"),
    ("c11", "7.981", "7.979"),
    ("c12", "7.979", "7.983"),
    ("c13", "12.41", "12.52"),
    ("c14", "31.04", "31.07"),
    ("c15", "52.60", "52.63"),
    ("c16", "71.05", "71.02"),
    ("c17", "86.15", "86.18"),
    ("c18", "50.03", "49.96"),
    ("c19", "30.01", "29.98"),
    ("c20", "20.00", "20.02"),
    ("c21", "200.05", "199.94"),
    ("c22", "40.01", "39.99"),
    ("c23", "100.03", "99.98"),
    ("c24", "ok", "ok"),
];

/// SHA-256 of the demo drawing.
pub fn demo_hash() -> Sha256Hex {
    sha256(DEMO_DRAWING)
}

/// Why the sample project could not be built. Every case is a bug in the app or its data.
#[derive(Debug, thiserror::Error)]
pub enum SampleError {
    /// The truth file of the demo drawing does not load.
    #[error("demo truth: {0}")]
    Truth(#[from] TruthError),
    /// The truth file and the sample data do not fit together.
    #[error("sample data: {0}")]
    Data(String),
    /// The shipped tolerance tables do not load.
    #[error("tolerance tables: {0}")]
    Tolerance(#[from] dimo_tolerance::ProjectContextError),
    /// The project refused a file operation.
    #[error(transparent)]
    Project(#[from] ProjectError),
    /// A command was refused.
    #[error(transparent)]
    Command(#[from] dimo_core::CommandError),
    /// The report export could not start.
    #[error(transparent)]
    Begin(#[from] dimo_export::BeginError),
    /// The report could not be rendered.
    #[error(transparent)]
    Export(#[from] dimo_export::ExportError),
    /// The issued report could not be recorded.
    #[error(transparent)]
    Record(#[from] dimo_export::RecordError),
}

impl From<SampleError> for CommandError {
    fn from(error: SampleError) -> Self {
        match error {
            SampleError::Project(e) => e.into(),
            SampleError::Command(e) => e.into(),
            SampleError::Begin(e) => e.into(),
            SampleError::Export(e) => e.into(),
            SampleError::Record(e) => e.into(),
            other => Self::internal(InternalReason::Bug, other),
        }
    }
}

fn time(text: &str) -> Result<Timestamp, SampleError> {
    Timestamp::parse(text).map_err(|e| SampleError::Data(format!("{text}: {e}")))
}

/// Where the balloon of a callout goes in the sample: up and to the left of its text, with
/// the leader on the left edge of the text, kept on the sheet.
pub(crate) fn placement(c: &TruthCharacteristic, sheet: Size) -> BalloonPlacement {
    const OFFSET: f64 = 26.0;
    const MARGIN: f64 = 14.0;
    let anchor = Point {
        x: c.region.center.x - c.region.size.width / 2.0,
        y: c.region.center.y,
    };
    BalloonPlacement {
        position: Point {
            x: (anchor.x - OFFSET).clamp(MARGIN, sheet.width - MARGIN),
            y: (anchor.y - OFFSET).clamp(MARGIN, sheet.height - MARGIN),
        },
        anchor,
    }
}

/// Builds the sample project: the demo drawing with a balloon on every callout of its truth
/// file, two measured parts and one issued inspection report. Pure: the same app gives the
/// same project every time (rule 11). Needs no PDF engine.
pub fn build_sample() -> Result<ProjectFile, SampleError> {
    let truth = TruthFile::from_json_str(DEMO_TRUTH)?;
    let mut env = FixedEnvironment::new();
    env.set_user(SAMPLE_INSPECTOR);
    env.set_time(time("2026-11-02T08:00:00Z")?);

    let sheets: Vec<SheetInfo> = truth
        .sheets
        .iter()
        .map(|s| SheetInfo {
            size: s.size,
            kind: s.kind,
            raster_dpi: None,
        })
        .collect();
    let drawing = import_drawing(
        DEMO_DRAWING.to_vec(),
        SAMPLE_FILE_NAME,
        DrawingSource::Pdf,
        &demo_hash(),
        &sheets,
        &mut env,
    )?;
    let defaults = IssueDefaults {
        company_name: SAMPLE_COMPANY.to_owned(),
        inspector: SAMPLE_INSPECTOR.to_owned(),
        today: SAMPLE_DATE.to_owned(),
    };
    let options = CreateOptions {
        info: ProjectInfo {
            part_number: "DM-0001".to_owned(),
            part_name: "Demo plate".to_owned(),
            customer: "Example customer".to_owned(),
            order_reference: "PO 1001".to_owned(),
        },
        report_info: initial_report_info(&defaults),
        autosave_base: None,
    };
    let mut session = ProjectSession::create(drawing, options)?;
    accept_callouts(&mut session, &truth, &mut env)?;
    measure_parts(&mut session, &truth, &mut env)?;
    issue_report(&mut session, &defaults, &mut env)?;
    Ok(session.to_file())
}

/// The callouts of the truth file, read as box select reads them and accepted as one step
/// (ADR 0006).
fn accept_callouts(
    session: &mut ProjectSession,
    truth: &TruthFile,
    env: &mut FixedEnvironment,
) -> Result<(), SampleError> {
    let engine = ToleranceEngine::of_project(&session.project().settings.tolerance, [])?;
    let revision_sheets = session
        .project()
        .current_revision()
        .map(|r| r.sheets.clone())
        .unwrap_or_default();
    let mut proposals = Vec::with_capacity(truth.characteristics.len());
    for c in &truth.characteristics {
        let sheet = usize::try_from(c.sheet)
            .ok()
            .and_then(|index| revision_sheets.get(index))
            .ok_or_else(|| SampleError::Data(format!("{}: no sheet {}", c.id, c.sheet)))?;
        let measures = Measures {
            shorter_leg: c.shorter_leg,
            thickness: None,
        };
        let reading = read_callout(&c.requirement_text, false, sheet.unit, &engine, &measures);
        let source = SourceRegion {
            sheet: sheet.id,
            region: c.region,
            text_source: TextSource::PdfText,
            raw_text: Some(c.requirement_text.clone()),
        };
        proposals.push(Proposal {
            kind: reading.kind,
            requirement_text: reading.requirement_text,
            nominal: reading.nominal,
            unit: reading.unit,
            upper_dev: reading.upper_dev,
            lower_dev: reading.lower_dev,
            upper_limit: reading.upper_limit,
            lower_limit: reading.lower_limit,
            fit: reading.fit,
            role: DimensionRole::of(reading.derivation.as_ref()),
            derivation: reading.derivation,
            quantity: reading.quantity,
            inspect: reading.inspect,
            parse_error: reading.parse_error,
            parse_hints: reading.parse_hints,
            job_id: None,
            engines: reading.engines,
            shorter_leg: reading.shorter_leg,
            ..Proposal::new(source, Origin::BoxSelect, placement(c, sheet.size))
        });
    }
    env.set_time(time("2026-11-02T08:10:00Z")?);
    session.execute(
        Command::AcceptProposals {
            proposals,
            insert_after: None,
        },
        env,
    )?;
    Ok(())
}

/// Two parts with a measured value for every characteristic.
fn measure_parts(
    session: &mut ProjectSession,
    truth: &TruthFile,
    env: &mut FixedEnvironment,
) -> Result<(), SampleError> {
    env.set_time(time("2026-11-02T09:00:00Z")?);
    session.execute(Command::AddSamples { count: 2 }, env)?;
    let samples: Vec<_> = session.project().samples.iter().map(|s| s.id).collect();
    let [first, second] = samples[..] else {
        return Err(SampleError::Data("expected two parts".to_owned()));
    };
    session.execute(
        Command::Batch {
            commands: [first, second]
                .into_iter()
                .map(|sample| Command::UpdateSample {
                    sample,
                    values: vec![SampleField::Date(SAMPLE_DATE.to_owned())],
                })
                .collect(),
        },
        env,
    )?;
    let ids: Vec<_> = session
        .project()
        .characteristics
        .iter()
        .map(|c| c.id)
        .collect();
    if ids.len() != truth.characteristics.len() {
        return Err(SampleError::Data(format!(
            "{} characteristics for {} callouts",
            ids.len(),
            truth.characteristics.len()
        )));
    }
    // A dimension without limits would be checked as OK or not OK (M3 decision 4). The sample
    // holds a measured value for every dimension, so they are all measured as values; which
    // of them have limits depends on the tables this build ships (D-43).
    let dimensions: Vec<_> = session
        .project()
        .characteristics
        .iter()
        .filter(|c| c.nominal.is_some())
        .map(|c| c.id)
        .collect();
    session.execute(
        Command::SetResultType {
            ids: dimensions,
            result_type: ResultType::Variable,
        },
        env,
    )?;
    let mut results = Vec::with_capacity(ids.len() * 2);
    for (characteristic, c) in ids.into_iter().zip(&truth.characteristics) {
        let (_, a, b) = SAMPLE_RESULTS
            .iter()
            .find(|(id, _, _)| *id == c.id)
            .ok_or_else(|| SampleError::Data(format!("{}: no sample values", c.id)))?;
        for (sample, text) in [(first, a), (second, b)] {
            results.push(ResultEntry {
                sample,
                characteristic,
                text: (*text).to_owned(),
                comment: None,
            });
        }
    }
    env.set_time(time("2026-11-02T10:30:00Z")?);
    session.execute(Command::SetResults { results }, env)?;
    Ok(())
}

/// One inspection report, exported as issued: the numbering is locked and the report recorded
/// with the hash of the file this app renders.
fn issue_report(
    session: &mut ProjectSession,
    defaults: &IssueDefaults,
    env: &mut FixedEnvironment,
) -> Result<(), SampleError> {
    env.set_time(time("2026-11-02T11:00:00Z")?);
    session.execute(
        Command::UpdateReportInfo {
            values: vec![ReportInfoField::ReportNumber("IR-0001".to_owned())],
        },
        env,
    )?;
    let format = ExportFormat::InspectionReportPdf;
    let begun = dimo_export::begin(session, env, format, true, defaults)?;
    let options = RenderOptions {
        format,
        language: Language::En,
        balloons: BalloonMode::PageContent,
        blank_columns: dimo_report::DEFAULT_BLANK_COLUMNS,
    };
    let report = dimo_export::render(&begun.snapshot.source(), options, None)?;
    let pending = begun
        .pending
        .ok_or_else(|| SampleError::Data("the report export is not issued".to_owned()))?;
    match pending.record(session, env, sha256(&report))? {
        Recorded::Done(_) => {}
        Recorded::ProjectChanged => {
            return Err(SampleError::Data(
                "the project changed during the export".to_owned(),
            ));
        }
    }
    Ok(())
}

/// Refuses early when unsaved changes would be dropped.
fn check_unsaved(app: &AppHandle, discard: bool) -> Result<(), CommandError> {
    if !discard && app.state::<SessionState>().has_unsaved_changes() {
        return Err(CommandError::UnsavedChanges);
    }
    Ok(())
}

/// Creates a new, unsaved project from a copy of the demo drawing shipped with the app (R.7).
/// No file dialog: the project asks for a place when it is saved. Unsaved changes of the open
/// project are refused with `unsaved_changes` unless `discard` is set; ask the user first.
#[tauri::command]
#[specta::specta]
pub async fn open_demo_drawing(app: AppHandle, discard: bool) -> Result<(), CommandError> {
    check_unsaved(&app, discard)?;
    let tiles = tile_service(&app.state::<TileState>())?;
    with_session(app, move |app, session| {
        let loaded = session.create_from_drawing_bytes(
            &tiles,
            DEMO_DRAWING.to_vec(),
            DEMO_FILE_NAME,
            discard,
        )?;
        emit(app, &loaded);
        Ok(())
    })
    .await
}

/// Opens the sample project as an unsaved copy (R.7): the demo drawing with balloons, limits,
/// two measured parts and one issued report. `discard` as for [`open_demo_drawing`].
#[tauri::command]
#[specta::specta]
pub async fn open_sample_project(app: AppHandle, discard: bool) -> Result<(), CommandError> {
    check_unsaved(&app, discard)?;
    let tiles = tile_service(&app.state::<TileState>())?;
    with_session(app, move |app, session| {
        session.ensure_can_replace(discard)?;
        let file = build_sample()?;
        let loaded = session.open_unsaved_file(&tiles, file, discard)?;
        emit(app, &loaded);
        Ok(())
    })
    .await
}

/// The steps of the guided example and which of them the open project shows as done (R.8).
/// Without a project, or on another drawing than the demo drawing, no step is done.
#[tauri::command]
#[specta::specta]
pub async fn guide_progress(app: AppHandle) -> Result<GuideProgress, CommandError> {
    with_session(app, |_, session| {
        Ok(dimo_core::guide_progress(session.project(), &demo_hash()))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_callout_has_sample_values() {
        let truth = TruthFile::from_json_str(DEMO_TRUTH).unwrap();
        let ids: Vec<&str> = truth
            .characteristics
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        let valued: Vec<&str> = SAMPLE_RESULTS.iter().map(|(id, _, _)| *id).collect();
        assert_eq!(ids, valued);
        assert_eq!(truth.drawing.sha256, demo_hash().to_string());
    }
}
