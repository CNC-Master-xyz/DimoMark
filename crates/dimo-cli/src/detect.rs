//! `dimo detect`: the recognition of a drawing or of the drawing of a project, as text or JSON
//! (FR-AUT-01).
//!
//! The recognition is the one detection job of the app ([`dimo_detect::detect_document`]):
//! per sheet the layout (sheet kind, frame, zone grid, title block fields, tables, views), the
//! feature control frames, basic dimensions, notes, title block statements and flag notes,
//! then the plain dimensions, with the links between them across sheets.
//!
//! Proposals are only proposed (rule 3, ADR 0006). For a project file the command stores them
//! as pending proposals with one `Command::AddProposals` (one undo step), for review in the
//! app, and saves the project; nothing is accepted. A second run proposes nothing the project
//! already has, pending or rejected. `--dry-run`, and a drawing file as input, only report.
//!
//! The report is [`DetectReport`], format `dimo.detect`, version 1.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use dimo_core::proposal::ProposalLink;
use dimo_core::{Command, Environment, Project, Proposal, SheetId};
use dimo_detect::layout::{SheetLayout, TitleFieldKind};
use dimo_detect::pipeline::UncoveredReason;
use dimo_detect::{
    DocumentContext, DocumentDetection, DocumentError, ToleranceEngine, balloon_size,
    detect_document, document_sheets, existing_regions,
};
use dimo_io::lock::LockOwner;
use dimo_io::project::{NewProject, ProjectFile, ProjectSession, create_from_drawing_file};
use dimo_pdf::PdfEngine;
use serde::Serialize;

use crate::env::CliEnvironment;
use crate::error::{CliError, Output};

/// The `format` value of the report.
pub const FORMAT: &str = "dimo.detect";

/// The `format_version` of the report.
pub const FORMAT_VERSION: u32 = 1;

/// The value of `detection`: the whole sheet detection ran.
pub const DETECTION: &str = "sheet";

/// The result of `dimo detect`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DetectReport {
    /// Always `dimo.detect`.
    pub format: &'static str,
    /// Version of this format, currently 1.
    pub format_version: u32,
    /// What was read.
    pub source: DetectSource,
    /// Always `sheet`: the recognition of whole sheets ran.
    pub detection: String,
    /// The sheets in page order.
    pub sheets: Vec<SheetDetection>,
    /// Links between the proposals (a frame that is a part of a dimension, a dimension or a
    /// flag that points at a note), by position in the proposals of all sheets in sheet order.
    pub links: Vec<ProposalLink>,
    /// Proposals stored in the project as pending proposals. 0 for a drawing file and with
    /// `--dry-run`.
    pub stored: usize,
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
    /// Text runs outside the title block, the tables and the zone labels that no proposal
    /// covers.
    pub uncovered_text: u32,
}

/// What the detection found on the sheets of a drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    /// One entry per sheet that was looked at.
    pub sheets: Vec<SheetDetection>,
    /// The links between the proposals of all sheets, by position.
    pub links: Vec<ProposalLink>,
}

impl Detection {
    fn of(found: DocumentDetection, numbers: &[u32]) -> Self {
        let sheets = found
            .sheets
            .into_iter()
            .zip(numbers)
            .map(|(outcome, &number)| {
                let uncovered = outcome
                    .result
                    .uncovered
                    .iter()
                    .filter(|u| u.reason == UncoveredReason::NotACallout)
                    .count();
                SheetDetection {
                    sheet: number,
                    sheet_id: outcome.sheet,
                    layout: outcome.layout,
                    proposals: outcome
                        .result
                        .proposals
                        .into_iter()
                        .map(|p| p.proposal)
                        .collect(),
                    uncovered_text: u32::try_from(uncovered).unwrap_or(u32::MAX),
                }
            })
            .collect();
        Self {
            sheets,
            links: found.links,
        }
    }

    /// Number of proposals of all sheets.
    pub fn proposal_count(&self) -> usize {
        self.sheets.iter().map(|s| s.proposals.len()).sum()
    }
}

/// The interpreter of `project` (spec 08 stage 7): the tolerance engine with the project's
/// settings and custom tables. If they do not load (which saving and opening prevent), the
/// command fails: unlike the app, where the user sees each proposal, it would store proposals
/// without limits unseen.
fn interpreter(
    project: &Project,
    custom_tables: &[(String, String)],
) -> Result<ToleranceEngine, CliError> {
    ToleranceEngine::of_project(
        &project.settings.tolerance,
        custom_tables
            .iter()
            .map(|(id, text)| (id.as_str(), text.as_str())),
    )
    .map_err(|e| {
        CliError::usage(format!(
            "cannot load the tolerance tables of the project: {e}"
        ))
    })
}

/// Runs the detection job on the sheets of the current revision of the project of `session`;
/// with `only_sheet` (from 1) on that sheet only. What the project has already (characteristics,
/// pending and rejected proposals) is not proposed again, and the new balloons keep clear of the
/// balloons that stand on each sheet ([`dimo_detect::placed_balloons`]).
pub fn detect_sheets(
    engine: &PdfEngine,
    session: &ProjectSession,
    only_sheet: Option<u32>,
) -> Result<Detection, CliError> {
    let project = session.project();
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
    let drawing = session
        .current_drawing()
        .ok_or_else(|| CliError::usage("the drawing of the project is missing"))?;
    let doc = engine
        .open(drawing.to_vec())
        .map_err(|e| CliError::usage(format!("cannot open the drawing: {e}")))?;
    let sheets: Vec<_> = document_sheets(project)
        .into_iter()
        .filter(|s| only_sheet.is_none_or(|n| s.index + 1 == n as usize))
        .collect();
    let numbers: Vec<u32> = sheets
        .iter()
        .map(|s| u32::try_from(s.index + 1).unwrap_or(u32::MAX))
        .collect();
    let interpreter = interpreter(project, &session.custom_tables())?;
    let existing = existing_regions(project);
    let markers: Vec<String> = project
        .profile
        .as_ref()
        .map(|p| p.classification.critical_markers.clone())
        .unwrap_or_default();
    // Each run of the tool is one job: the number after the highest job of the project.
    let job_id = project
        .proposals
        .iter()
        .filter_map(|p| p.proposal.job_id)
        .max()
        .map_or(1, |j| j.saturating_add(1));
    let context = DocumentContext {
        thickness: project.settings.tolerance.thickness,
        existing: &existing,
        critical_markers: &markers,
        balloon_size: balloon_size(project),
        ..DocumentContext::new(&interpreter, job_id)
    };
    let found =
        detect_document(&doc, &sheets, &context, &mut |_| {}, &|| false).map_err(|e| match e {
            DocumentError::Pdf { .. } => CliError::Failed(e.to_string()),
            DocumentError::Cancelled => CliError::Failed("detection was cancelled".into()),
        })?;
    Ok(Detection::of(found, &numbers))
}

/// Puts the proposals and links of `detection` into the project as pending proposals (one
/// undo step, FR-REV-06) and returns how many. Nothing becomes a characteristic.
pub fn store_proposals(
    session: &mut ProjectSession,
    env: &mut dyn Environment,
    detection: &Detection,
) -> Result<usize, CliError> {
    let proposals: Vec<Proposal> = detection
        .sheets
        .iter()
        .flat_map(|s| s.proposals.iter().cloned())
        .collect();
    let count = proposals.len();
    if count > 0 {
        session
            .execute(
                Command::AddProposals {
                    proposals,
                    links: detection.links.clone(),
                },
                env,
            )
            .map_err(|e| CliError::Failed(format!("cannot store the proposals: {e}")))?;
    }
    Ok(count)
}

/// Opens the input: a project file (locked unless `dry_run`, since the proposals are saved
/// into it) or a drawing file, which becomes a project in memory (never saved) so the
/// proposals have sheet IDs to name.
fn open_input(
    engine: &PdfEngine,
    path: &Path,
    dry_run: bool,
    env: &mut CliEnvironment,
) -> Result<(&'static str, ProjectSession), CliError> {
    let is_project = path.is_dir()
        || path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dimo"));
    if is_project {
        let session = if dry_run {
            let file = ProjectFile::load(path)
                .map_err(|e| CliError::usage(format!("cannot open the project: {e}")))?
                .file;
            ProjectSession::from_file(file, None)
        } else {
            let owner = LockOwner {
                user: env.user_name(),
                pid: std::process::id(),
                since: env.now(),
            };
            ProjectSession::open(path, &owner)
                .map_err(|e| CliError::usage(format!("cannot open the project: {e}")))?
                .0
        };
        return Ok(("project", session));
    }
    let created = create_from_drawing_file(path, engine, NewProject::default(), env)
        .map_err(|e| CliError::usage(format!("cannot read {}: {e}", path.display())))?;
    Ok(("drawing", created.session))
}

/// `dimo detect`: reads `input`, runs the detection and, for a project without `dry_run`,
/// stores the proposals and saves the project.
pub fn detect_path(
    engine: &PdfEngine,
    input: &Path,
    only_sheet: Option<u32>,
    dry_run: bool,
    env: &mut CliEnvironment,
) -> Result<DetectReport, CliError> {
    let (kind, mut session) = open_input(engine, input, dry_run, env)?;
    let revision = session
        .project()
        .current_revision()
        .ok_or_else(|| CliError::usage("the project has no drawing"))?;
    let source = DetectSource {
        kind,
        file: revision.file_name.clone(),
        sha256: revision.sha256.to_hex(),
    };
    let detection = detect_sheets(engine, &session, only_sheet)?;
    let mut stored = 0;
    if kind == "project" && !dry_run && detection.proposal_count() > 0 {
        stored = store_proposals(&mut session, env, &detection)?;
        session
            .save()
            .map_err(|e| CliError::Failed(format!("cannot save the project: {e}")))?;
    }
    Ok(DetectReport {
        format: FORMAT,
        format_version: FORMAT_VERSION,
        source,
        detection: DETECTION.to_owned(),
        sheets: detection.sheets,
        links: detection.links,
        stored,
    })
}

/// The report as JSON text: pretty printed, final newline.
pub fn to_json(report: &DetectReport) -> String {
    let mut text = serde_json::to_string_pretty(report).unwrap_or_default();
    text.push('\n');
    text
}

/// Proposals per kind, as `kind count` pairs in name order.
fn kind_counts(proposals: &[Proposal]) -> String {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for p in proposals {
        *counts.entry(field_name(&p.kind)).or_default() += 1;
    }
    counts
        .iter()
        .map(|(kind, n)| format!("{kind} {n}"))
        .collect::<Vec<_>>()
        .join(", ")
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
        let kinds = kind_counts(&sheet.proposals);
        let _ = writeln!(
            text,
            "  proposals: {}{}, uncovered text: {}",
            sheet.proposals.len(),
            if kinds.is_empty() {
                String::new()
            } else {
                format!(" ({kinds})")
            },
            sheet.uncovered_text
        );
    }
    let total: usize = report.sheets.iter().map(|s| s.proposals.len()).sum();
    let _ = writeln!(text, "proposals: {total}, links: {}", report.links.len());
    if report.source.kind == "project" {
        let _ = writeln!(text, "stored as pending proposals: {}", report.stored);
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
    dry_run: bool,
    env: &mut CliEnvironment,
) -> Result<Output, CliError> {
    let report = detect_path(engine, input, only_sheet, dry_run, env)?;
    Ok(Output::text(if json {
        to_json(&report)
    } else {
        to_text(&report)
    }))
}
