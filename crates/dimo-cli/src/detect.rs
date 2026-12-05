//! `dimo detect`: what the recognition finds on a drawing, as text or JSON (FR-AUT-01).
//!
//! For each sheet the report holds the layout (sheet kind, frame, zone grid, title block
//! fields, tables, views: [`dimo_detect::layout::detect_layout`]), the proposals of the
//! recognition and the number of text runs on the drawing area that no proposal covers.
//! Proposals are only proposed (rule 3, ADR 0006): the command never changes a project file.
//! [`store_proposals`] puts them into a project as pending proposals, as the app does, for the
//! review queue; it never accepts them.
//!
//! The report is [`DetectReport`], format `dimo.detect`, version 1.
//!
//! The proposals come from one function, [`propose_sheet`]. Until the sheet detection of the
//! recognition pipeline is built in, it returns no proposals and the report says
//! `"detection": "not built in"`.

use std::fmt::Write as _;
use std::path::Path;

use dimo_core::{Command, Environment, Project, Proposal, Sheet, SheetId};
use dimo_detect::layout::{LayoutOptions, SheetLayout, TitleFieldKind, detect_layout};
use dimo_io::project::{NewProject, ProjectFile, ProjectSession, create_from_drawing_file};
use dimo_pdf::{Document, PdfEngine, PdfError};
use serde::Serialize;

use crate::env::CliEnvironment;
use crate::error::{CliError, Output};

/// The `format` value of the report.
pub const FORMAT: &str = "dimo.detect";

/// The `format_version` of the report.
pub const FORMAT_VERSION: u32 = 1;

/// The value of `detection` while no proposals are made.
pub const NOT_BUILT_IN: &str = "not built in";

/// The result of `dimo detect`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DetectReport {
    /// Always `dimo.detect`.
    pub format: &'static str,
    /// Version of this format, currently 1.
    pub format_version: u32,
    /// What was read.
    pub source: DetectSource,
    /// `not built in` while the recognition makes no proposals, else `sheet`.
    pub detection: String,
    /// The sheets in page order.
    pub sheets: Vec<SheetDetection>,
}

/// The input of a detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DetectSource {
    /// `project` or `drawing`.
    pub kind: &'static str,
    /// File name of the drawing (for a project, of its current revision).
    pub file: String,
    /// SHA-256 of the drawing file.
    pub sha256: String,
}

/// The detection on one sheet.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SheetDetection {
    /// Sheet number, starting at 1.
    pub sheet: u32,
    /// The ID of the sheet in the project the proposals refer to.
    pub sheet_id: SheetId,
    /// Sheet kind, frame, zone grid, title block, tables and views.
    pub layout: SheetLayout,
    /// The proposals (the format of `project.json`, with confidence).
    pub proposals: Vec<Proposal>,
    /// Text runs inside the drawing area that no proposal covers.
    pub uncovered_text: u32,
}

/// What [`propose_sheet`] makes of one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetProposals {
    /// `not built in` or `sheet`, see [`DetectReport::detection`].
    pub detection: &'static str,
    /// The proposals.
    pub proposals: Vec<Proposal>,
    /// Text runs in the drawing area that no proposal covers.
    pub uncovered_text: u32,
}

/// THE ONE PLACE where the recognition of a sheet is called. Today it makes no proposals: it
/// counts the text of the drawing area, all of it uncovered. The sheet detection of the
/// recognition pipeline replaces the body of this function; `sheet` carries the ID the
/// proposals must name, `layout` is the layout of the sheet.
pub fn propose_sheet(
    doc: &Document,
    sheet: &Sheet,
    layout: &SheetLayout,
) -> Result<SheetProposals, PdfError> {
    let runs = doc.text_runs(sheet.index as usize)?;
    let excluded = layout.excluded_regions();
    let area = layout.drawing_area();
    let uncovered = runs
        .iter()
        .filter(|run| !run.text.trim().is_empty())
        .filter(|run| {
            let (x, y) = (
                run.bbox.origin.x + run.bbox.size.width / 2.0,
                run.bbox.origin.y + run.bbox.size.height / 2.0,
            );
            let inside = |r: &dimo_core::Rect| {
                x >= r.origin.x
                    && x <= r.origin.x + r.size.width
                    && y >= r.origin.y
                    && y <= r.origin.y + r.size.height
            };
            area.as_ref().is_none_or(inside) && !excluded.iter().any(inside)
        })
        .count();
    Ok(SheetProposals {
        detection: NOT_BUILT_IN,
        proposals: Vec::new(),
        uncovered_text: u32::try_from(uncovered).unwrap_or(u32::MAX),
    })
}

/// The project and drawing a detection reads.
#[derive(Debug, Clone)]
pub struct DetectInput {
    /// `project` or `drawing`.
    pub kind: &'static str,
    /// The project: the saved one, or one made in memory from a drawing.
    pub project: Project,
    /// The drawing file of the current revision.
    pub drawing: Vec<u8>,
}

/// Reads a project file or a drawing file. A drawing becomes a project in memory (never saved)
/// so the proposals have sheet IDs to name.
pub fn load_input(
    engine: &PdfEngine,
    path: &Path,
    env: &mut CliEnvironment,
) -> Result<DetectInput, CliError> {
    let is_project = path.is_dir()
        || path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dimo"));
    if is_project {
        let file = ProjectFile::load(path)
            .map_err(|e| CliError::usage(format!("cannot open the project: {e}")))?
            .file;
        let revision = file
            .project
            .current_revision()
            .ok_or_else(|| CliError::usage("the project has no drawing"))?;
        let drawing = file
            .drawing(&revision.sha256)
            .ok_or_else(|| CliError::usage("the drawing of the project is missing"))?
            .to_vec();
        return Ok(DetectInput {
            kind: "project",
            project: file.project.clone(),
            drawing,
        });
    }
    let created = create_from_drawing_file(path, engine, NewProject::default(), env)
        .map_err(|e| CliError::usage(format!("cannot read {}: {e}", path.display())))?;
    let session: ProjectSession = created.session;
    Ok(DetectInput {
        kind: "drawing",
        project: session.project().clone(),
        drawing: session
            .current_drawing()
            .map(<[u8]>::to_vec)
            .ok_or_else(|| {
                CliError::Failed("the drawing is missing from the new project".into())
            })?,
    })
}

/// Detects on the sheets of the current revision of `project`; with `only_sheet` (from 1) on
/// that sheet only.
pub fn detect_sheets(
    engine: &PdfEngine,
    project: &Project,
    drawing: &[u8],
    only_sheet: Option<u32>,
) -> Result<(String, Vec<SheetDetection>), CliError> {
    let revision = project
        .current_revision()
        .ok_or_else(|| CliError::usage("the project has no drawing"))?;
    if matches!(revision.source, dimo_core::DrawingSource::Image { .. }) {
        return Err(CliError::usage(
            "detection reads PDF drawings; the drawing is a photo or scan",
        ));
    }
    if let Some(number) = only_sheet
        && !revision.sheets.iter().any(|s| s.index + 1 == number)
    {
        return Err(CliError::usage(format!(
            "the drawing has no sheet {number} (it has {})",
            revision.sheets.len()
        )));
    }
    let doc = engine
        .open(drawing.to_vec())
        .map_err(|e| CliError::usage(format!("cannot open the drawing: {e}")))?;
    let options = LayoutOptions::default();
    let mut detection = NOT_BUILT_IN;
    let mut sheets = Vec::new();
    for sheet in &revision.sheets {
        if only_sheet.is_some_and(|n| n != sheet.index + 1) {
            continue;
        }
        let failed = |e: PdfError| CliError::Failed(format!("sheet {}: {e}", sheet.index + 1));
        let layout = detect_layout(&doc, sheet.index as usize, &options).map_err(failed)?;
        let found = propose_sheet(&doc, sheet, &layout).map_err(failed)?;
        detection = found.detection;
        sheets.push(SheetDetection {
            sheet: sheet.index + 1,
            sheet_id: sheet.id,
            layout,
            proposals: found.proposals,
            uncovered_text: found.uncovered_text,
        });
    }
    Ok((detection.to_owned(), sheets))
}

/// `dimo detect`: reads `input` and reports the detection.
pub fn detect_path(
    engine: &PdfEngine,
    input: &Path,
    only_sheet: Option<u32>,
    env: &mut CliEnvironment,
) -> Result<DetectReport, CliError> {
    let read = load_input(engine, input, env)?;
    let revision = read
        .project
        .current_revision()
        .ok_or_else(|| CliError::usage("the project has no drawing"))?;
    let source = DetectSource {
        kind: read.kind,
        file: revision.file_name.clone(),
        sha256: revision.sha256.to_hex(),
    };
    let (detection, sheets) = detect_sheets(engine, &read.project, &read.drawing, only_sheet)?;
    Ok(DetectReport {
        format: FORMAT,
        format_version: FORMAT_VERSION,
        source,
        detection,
        sheets,
    })
}

/// Puts the proposals of `sheets` into the project as pending proposals (one undo step,
/// FR-REV-06) and returns how many. Nothing becomes a characteristic.
pub fn store_proposals(
    session: &mut ProjectSession,
    env: &mut dyn Environment,
    sheets: &[SheetDetection],
) -> Result<usize, CliError> {
    let proposals: Vec<Proposal> = sheets.iter().flat_map(|s| s.proposals.clone()).collect();
    let count = proposals.len();
    if count > 0 {
        session
            .execute(
                Command::AddProposals {
                    proposals,
                    links: Vec::new(),
                },
                env,
            )
            .map_err(|e| CliError::Failed(format!("cannot store the proposals: {e}")))?;
    }
    Ok(count)
}

/// The report as JSON text: pretty printed, final newline.
pub fn to_json(report: &DetectReport) -> String {
    let mut text = serde_json::to_string_pretty(report).unwrap_or_default();
    text.push('\n');
    text
}

/// The report as text for people.
pub fn to_text(report: &DetectReport) -> String {
    let mut text = format!(
        "{} {} ({})\ndetection: {}\n",
        report.source.kind, report.source.file, report.source.sha256, report.detection
    );
    for sheet in &report.sheets {
        let layout = &sheet.layout;
        let grid = layout.zone_grid.as_ref().map_or_else(
            || "none".to_owned(),
            |g| format!("{} x {}", g.grid.columns(), g.grid.rows()),
        );
        let _ = writeln!(
            text,
            "sheet {} ({}): frame {}, zone grid {}, {} tables, {} views",
            sheet.sheet,
            field_name(&layout.kind),
            if layout.frame.is_some() { "yes" } else { "no" },
            grid,
            layout.tables.len(),
            layout.views.len(),
        );
        for field in layout.fields() {
            let _ = writeln!(
                text,
                "  {}: {}",
                kind_name(field.kind),
                field.text.split_whitespace().collect::<Vec<_>>().join(" ")
            );
        }
        let _ = writeln!(
            text,
            "  proposals: {}, uncovered text: {}",
            sheet.proposals.len(),
            sheet.uncovered_text
        );
    }
    text
}

fn kind_name(kind: TitleFieldKind) -> String {
    field_name(&kind)
}

fn field_name<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The `detect` command: the report as text or JSON.
pub fn run(
    engine: &PdfEngine,
    input: &Path,
    only_sheet: Option<u32>,
    json: bool,
    env: &mut CliEnvironment,
) -> Result<Output, CliError> {
    let report = detect_path(engine, input, only_sheet, env)?;
    Ok(Output::text(if json {
        to_json(&report)
    } else {
        to_text(&report)
    }))
}
