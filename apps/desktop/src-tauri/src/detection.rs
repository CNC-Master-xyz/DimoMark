//! Auto detect in the app (A.12, FR-REC-03, FR-REC-09, FR-REC-10, FR-DOC-08, ADR 0006).
//!
//! [`start_detection`] runs the detection of `dimo_detect` ([`dimo_detect::detect_document`])
//! on the current sheet or on all sheets of the current drawing as a job ([`crate::job`]):
//! progress as `job-progress`, cancel with `cancel_job`, the end as one [`DetectionFinished`]
//! event. The job works on a copy of the project taken at the start ([`DetectionBasis`]):
//!
//! - what the project has already (characteristics, pending and rejected proposals) is not
//!   proposed again ([`dimo_detect::existing_regions`]), so a second run adds nothing new;
//! - new balloons keep clear of the balloons on each sheet ([`dimo_detect::document_sheets`]);
//! - callouts are read with the tolerance engine, thickness and critical markers of the
//!   project, as box select reads them ([`crate::recognition::interpreter`]).
//!
//! The found proposals go into the project with one `Command::AddProposals` through the
//! session (one undo step, sent as `project-patched`); nothing is accepted. A cancelled job
//! proposes nothing. If the project changed while the job ran (any command, undo or redo, or
//! another project), nothing is added and the outcome says so: the run was planned against
//! regions and balloons that may no longer be there. The user runs it again.
//!
//! The title block and the general tolerance statement each sheet shows are offered after the
//! run ([`TitleBlockOffer`], `dimo_detect::takeover`); [`take_over_title_block`] applies what
//! the user chose as one undo step and returns the offer to update the characteristics that
//! follow a new general tolerance (M3 decision 22).
//!
//! A photo or scan has no text layer: the run then finds nothing, and the summary says per
//! sheet that it has no text. With OCR on (A.30, experimental, [`crate::ocr`]) such sheets and
//! PDF sheets without text are read by OCR instead ([`dimo_detect::ocr_sheet`]); their
//! proposals carry the OCR text source and a lower confidence, and the summary marks the
//! sheet. A sheet OCR cannot read is reported as a sheet without text; the job goes on.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use dimo_core::sheet::{SheetKind, TitleBlockField};
use dimo_core::{Command, DrawingSource, Project, SheetId};
use dimo_detect::pipeline::UncoveredReason;
use dimo_detect::{
    DetectedTitleBlock, DocumentContext, DocumentDetection, DocumentError, DocumentSheet,
    OcrSettings, OcrText, OfferedSetting, PreparedSheet, TakeOver, apply_ocr, balloon_size,
    detect_document, detect_prepared, detected_title_block, document_sheets, existing_regions,
    ocr_sheet, offered_settings, prepare_ocr_sheet, read_sheet, take_over_command,
};
use dimo_pdf::tiles::TileService;
use dimo_pdf::{Document, RasterSource};
use dimo_tolerance::TableSet;
use dimo_vision::{OcrEngine, OcrError};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::ipc::{CommandError, InternalReason, JobId, RejectReason, tile_service};
use crate::job::{self, JobStop};
use crate::project::{SessionState, emit, emit_patched, with_session};
use crate::session::{AppSession, ChangeStamp, ProjectPatched};
use crate::tiles::TileState;
use crate::tolerance::{GeneralOffer, general_key, offer_since, tables_unavailable};

/// Which sheets a detection run looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum DetectionScope {
    /// Every sheet of the current drawing revision.
    AllSheets,
    /// One sheet of the current drawing revision.
    Sheet {
        /// The sheet.
        sheet: SheetId,
    },
}

/// What a detection run did on one sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct SheetResult {
    /// The sheet.
    pub sheet: SheetId,
    /// Sheet number, from 1.
    pub number: u32,
    /// Proposals added to the review queue.
    pub added: u32,
    /// Callouts left out because the project has them already (characteristics, pending or
    /// rejected proposals).
    pub skipped_existing: u32,
    /// Text outside the title block, tables and zone labels that no proposal covers, for the
    /// coverage view (FR-REV-05).
    pub uncovered: u32,
    /// The line work of the sheet was cut off at the limit of the PDF reader: frames and flag
    /// notes may be missing.
    pub truncated: bool,
    /// False for a sheet without text to read: no PDF text (photo, scan, text as curves) and
    /// no OCR. Detection found nothing there.
    pub has_text: bool,
    /// The text of the sheet was read by OCR (A.30, experimental).
    pub ocr: bool,
}

/// What the title block of the drawing offers after a run (FR-DOC-08). Nothing of it is in the
/// project until [`take_over_title_block`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct TitleBlockOffer {
    /// The title block per sheet as read. Send it back with [`take_over_title_block`].
    pub blocks: Vec<DetectedTitleBlock>,
    /// The fields read, each from the first sheet that has it, sorted by key, for display.
    pub fields: Vec<TitleBlockField>,
    /// The settings that differ from the project and can be taken over.
    pub settings: Vec<OfferedSetting>,
}

/// The summary of a finished detection run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct DetectionSummary {
    /// Proposals added to the review queue, on all sheets.
    pub added: u32,
    /// Links between them (a frame that belongs to a dimension, a flag that names a note).
    pub links: u32,
    /// Flag marks without a note; nothing was proposed for them.
    pub unmatched_flags: u32,
    /// One entry per sheet of the run, in page order.
    pub sheets: Vec<SheetResult>,
    /// What the title block offers, `null` if nothing was read or the project has it already.
    pub title_block: Option<TitleBlockOffer>,
}

/// How a detection job ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DetectionOutcome {
    /// The proposals are in the review queue (one undo step, sent as `project-patched`).
    Done {
        /// What was found.
        summary: DetectionSummary,
    },
    /// The project changed while the job ran; nothing was added. Run it again.
    ProjectChanged,
    /// Cancelled with `cancel_job`; nothing was added.
    Cancelled,
    /// The drawing could not be read; nothing was added.
    Failed {
        /// Why.
        error: CommandError,
    },
}

/// A detection job ended. Event `detection-finished`, once per job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "snake_case")]
pub struct DetectionFinished {
    /// The job.
    pub id: JobId,
    /// Result.
    pub outcome: DetectionOutcome,
}

/// Result of taking over the title block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct TitleBlockTaken {
    /// The change as one undo step, also sent as `project-patched`; empty if nothing changed.
    pub patched: ProjectPatched,
    /// If the general tolerance changed and characteristics would follow it: the offer to
    /// update them (M3 decision 22). `null` otherwise.
    pub general_offer: Option<GeneralOffer>,
}

/// What a detection job reads from the open project before it runs.
#[derive(Debug)]
pub struct DetectionBasis {
    /// A copy of the project.
    pub project: Project,
    /// The drawing; `None` for a photo or scan.
    pub document: Option<Arc<Document>>,
    /// The drawing as the tile service draws it, PDF or image; what OCR reads.
    pub source: Option<Arc<dyn RasterSource>>,
    /// The OCR engine, if OCR is on and loaded ([`crate::ocr::OcrState::engine`]). `None`
    /// keeps detection to PDF text.
    pub ocr: Option<Arc<dyn OcrEngine>>,
    /// The sheets of the run, with their balloons.
    pub sheets: Vec<DocumentSheet>,
    /// Custom tolerance tables of the project as (id, file text).
    pub custom_tables: Vec<(String, String)>,
    /// The state of the project the run is planned for.
    pub stamp: ChangeStamp,
}

/// What [`detect`] found, ready to apply.
#[derive(Debug, Clone, PartialEq)]
pub struct Detected {
    /// The command that adds the proposals, `None` if nothing was found.
    pub command: Option<Command>,
    /// Summary without the title block offer, which depends on the project after the run.
    pub summary: DetectionSummary,
    /// The title block of each sheet that has one.
    pub blocks: Vec<DetectedTitleBlock>,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// What a run of `scope` reads from the open project of `session`; the drawing comes from
/// `tiles`. Refused for a sheet that is not on the current drawing revision.
pub fn basis(
    session: &AppSession,
    tiles: &TileService,
    scope: DetectionScope,
) -> Result<DetectionBasis, CommandError> {
    let stamp = session.change_stamp()?;
    let project = session.project().ok_or(CommandError::NoProject)?;
    let revision = project.current_revision().ok_or(CommandError::NoProject)?;
    let sheets: Vec<DocumentSheet> = document_sheets(project)
        .into_iter()
        .filter(|s| match scope {
            DetectionScope::AllSheets => true,
            DetectionScope::Sheet { sheet } => s.id == sheet,
        })
        .collect();
    if let DetectionScope::Sheet { sheet } = scope
        && sheets.is_empty()
    {
        return Err(CommandError::Rejected {
            reason: RejectReason::UnknownSheet,
            message: format!("sheet {sheet} is not a sheet of the current drawing"),
        });
    }
    let document = match revision.source {
        DrawingSource::Image { .. } => None,
        DrawingSource::Pdf => {
            let key = session.drawing_key().ok_or(CommandError::NoProject)?;
            Some(tiles.document(&key).ok_or_else(|| {
                CommandError::internal(
                    InternalReason::Bug,
                    "the drawing of the project is not open",
                )
            })?)
        }
    };
    let source = session.drawing_key().and_then(|key| tiles.source(&key));
    Ok(DetectionBasis {
        project: project.clone(),
        document,
        source,
        ocr: None,
        sheets,
        custom_tables: session.custom_tables()?,
        stamp,
    })
}

/// The job number stored on the proposals: one after the highest of the project, so the
/// proposals of one run share it and differ from earlier runs.
fn proposal_job(project: &Project) -> u32 {
    project
        .proposals
        .iter()
        .filter_map(|p| p.proposal.job_id)
        .max()
        .map_or(1, |j| j.saturating_add(1))
}

/// Runs the detection of `basis` (the job's work, without Tauri). Checks `cancel` before each
/// sheet of each step; `progress` gets the done share and the step.
pub fn detect(
    basis: &DetectionBasis,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f64, &str),
) -> Result<Detected, JobStop> {
    let ocr = basis.ocr.as_deref().zip(basis.source.as_deref());
    let project = &basis.project;
    let interpreter =
        crate::recognition::settings_interpreter(&project.settings.tolerance, &basis.custom_tables);
    let existing = existing_regions(project);
    let markers: Vec<String> = project
        .profile
        .as_ref()
        .map(|p| p.classification.critical_markers.clone())
        .unwrap_or_default();
    let context = DocumentContext {
        thickness: project.settings.tolerance.thickness,
        existing: &existing,
        critical_markers: &markers,
        balloon_size: balloon_size(project),
        ..DocumentContext::new(interpreter.as_ref(), proposal_job(project))
    };
    let mut report = |p: dimo_detect::DetectProgress| {
        #[allow(clippy::cast_precision_loss, reason = "a few sheets")]
        let fraction = p.done() as f64 / p.total().max(1) as f64;
        let step = match p.step {
            dimo_detect::DetectStep::Read => "read",
            dimo_detect::DetectStep::Detect => "detect",
        };
        progress(fraction, step);
    };
    let cancelled = || cancel.load(Ordering::SeqCst);
    let stop = |error| match error {
        DocumentError::Cancelled => JobStop::Cancelled,
        DocumentError::Pdf { source, .. } => JobStop::Failed(source.into()),
    };
    let (found, read_by_ocr) = match (ocr, &basis.document) {
        (Some((engine, source)), document) => {
            let input = OcrInput {
                engine,
                source,
                document: document.as_deref(),
            };
            let (prepared, texts) =
                read_with_ocr(basis, &input, &context, &mut report, &cancelled)?;
            let mut found =
                detect_prepared(&prepared, &context, &mut report, &cancelled).map_err(stop)?;
            for (outcome, text) in found.sheets.iter_mut().zip(&texts) {
                if let Some(text) = text {
                    apply_ocr(outcome, text);
                }
            }
            (found, texts.iter().map(Option::is_some).collect())
        }
        (None, Some(document)) => {
            let found = detect_document(document, &basis.sheets, &context, &mut report, &cancelled)
                .map_err(stop)?;
            let none = vec![false; found.sheets.len()];
            (found, none)
        }
        // A photo or scan without OCR: no text to read.
        (None, None) => return Ok(no_text(basis)),
    };
    Ok(detected(&found, &read_by_ocr))
}

/// The result of a run on a drawing without text to read: a photo or scan without OCR.
fn no_text(basis: &DetectionBasis) -> Detected {
    Detected {
        command: None,
        summary: DetectionSummary {
            added: 0,
            links: 0,
            unmatched_flags: 0,
            sheets: basis
                .sheets
                .iter()
                .map(|s| SheetResult {
                    sheet: s.id,
                    number: count(s.index + 1),
                    added: 0,
                    skipped_existing: 0,
                    uncovered: 0,
                    truncated: false,
                    has_text: false,
                    ocr: false,
                })
                .collect(),
            title_block: None,
        },
        blocks: Vec::new(),
    }
}

/// What [`read_with_ocr`] reads from.
struct OcrInput<'a> {
    engine: &'a dyn OcrEngine,
    source: &'a dyn RasterSource,
    document: Option<&'a Document>,
}

/// Step 1 of a run with OCR (A.30): sheets with PDF text are read as before, the others by
/// OCR. A sheet OCR cannot read gets no text (logged); a cancel stops the run. Returns the
/// read sheets and, per sheet, the OCR text if it was read by OCR.
fn read_with_ocr(
    basis: &DetectionBasis,
    input: &OcrInput<'_>,
    context: &DocumentContext<'_>,
    progress: &mut dyn FnMut(dimo_detect::DetectProgress),
    cancelled: &dyn Fn() -> bool,
) -> Result<(Vec<PreparedSheet>, Vec<Option<OcrText>>), JobStop> {
    let sheets = basis.sheets.len();
    let mut prepared = Vec::with_capacity(sheets);
    let mut texts = Vec::with_capacity(sheets);
    for (position, sheet) in basis.sheets.iter().enumerate() {
        if cancelled() {
            return Err(JobStop::Cancelled);
        }
        let kind = input
            .source
            .sheet_kind(sheet.index)
            .map_err(|e| JobStop::Failed(e.into()))?;
        let pdf_text = input.document.filter(|_| kind == SheetKind::VectorText);
        if let Some(document) = pdf_text {
            let read =
                read_sheet(document, sheet, context).map_err(|e| JobStop::Failed(e.into()))?;
            prepared.push(read);
            texts.push(None);
        } else {
            let size = input
                .source
                .sheet_size(sheet.index)
                .map_err(|e| JobStop::Failed(e.into()))?;
            let settings = OcrSettings::for_kind(kind);
            let text = match ocr_sheet(
                input.source,
                sheet.index,
                input.engine,
                &settings,
                cancelled,
            ) {
                Ok(text) => Some(text),
                Err(OcrError::Cancelled) => return Err(JobStop::Cancelled),
                Err(error) => {
                    tracing::warn!(sheet = sheet.index + 1, "OCR failed: {error}");
                    None
                }
            };
            let empty = OcrText {
                engine: input.engine.name().to_owned(),
                model_version: input.engine.model_version().to_owned(),
                lines: Vec::new(),
                skew: 0.0,
            };
            prepared.push(prepare_ocr_sheet(
                sheet.clone(),
                size,
                text.as_ref().unwrap_or(&empty),
                context,
            ));
            texts.push(text);
        }
        progress(dimo_detect::DetectProgress {
            step: dimo_detect::DetectStep::Read,
            sheet: position,
            sheets,
        });
    }
    Ok((prepared, texts))
}

/// The command, summary and title blocks of a finished run. `read_by_ocr` says per sheet
/// whether its text came from OCR.
fn detected(found: &DocumentDetection, read_by_ocr: &[bool]) -> Detected {
    let sheets = found
        .sheets
        .iter()
        .enumerate()
        .map(|(position, s)| {
            let ocr = read_by_ocr.get(position).copied().unwrap_or(false);
            SheetResult {
                sheet: s.sheet,
                number: count(s.index + 1),
                added: count(s.result.proposals.len()),
                skipped_existing: count(s.result.skipped_existing),
                uncovered: count(
                    s.result
                        .uncovered
                        .iter()
                        .filter(|u| u.reason == UncoveredReason::NotACallout)
                        .count(),
                ),
                truncated: s.truncated,
                has_text: ocr || s.layout.kind == SheetKind::VectorText,
                ocr,
            }
        })
        .collect();
    let blocks = found
        .sheets
        .iter()
        .filter_map(|s| {
            detected_title_block(&s.layout).map(|title_block| DetectedTitleBlock {
                sheet: s.sheet,
                title_block,
            })
        })
        .collect();
    Detected {
        command: found.add_proposals(),
        summary: DetectionSummary {
            added: count(found.proposal_count()),
            links: count(found.links.len()),
            unmatched_flags: count(found.unmatched_flags.len()),
            sheets,
            title_block: None,
        },
        blocks,
    }
}

/// The offer of `blocks` for the project of `session`, `None` if it has nothing to offer: no
/// title block read, every setting equal and every sheet storing what was read.
pub fn title_block_offer(
    session: &AppSession,
    blocks: Vec<DetectedTitleBlock>,
) -> Result<Option<TitleBlockOffer>, CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let tables = TableSet::shipped_shared().map_err(tables_unavailable)?;
    let settings = offered_settings(project, &blocks, tables);
    let stored = blocks.iter().all(|b| {
        project
            .sheet(b.sheet)
            .is_some_and(|s| s.title_block.as_ref() == Some(&b.title_block))
    });
    if blocks.is_empty() || (settings.is_empty() && stored) {
        return Ok(None);
    }
    let mut fields: Vec<TitleBlockField> = Vec::new();
    for field in blocks.iter().flat_map(|b| &b.title_block.fields) {
        if !fields.iter().any(|f| f.key == field.key) {
            fields.push(field.clone());
        }
    }
    fields.sort_by_key(|f| f.key);
    Ok(Some(TitleBlockOffer {
        blocks,
        fields,
        settings,
    }))
}

/// How [`apply`] ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Applied {
    /// The proposals are in the project; the patch is `None` if there were none.
    Done {
        /// The change, to send as `project-patched`.
        patched: Option<Box<ProjectPatched>>,
        /// The summary with the title block offer.
        summary: DetectionSummary,
    },
    /// The project changed since `stamp`; nothing was added.
    ProjectChanged,
}

/// Adds the proposals of `detected` to the open project as one undo step, if it is still the
/// state `stamp` names.
pub fn apply(
    session: &mut AppSession,
    stamp: ChangeStamp,
    detected: Detected,
) -> Result<Applied, CommandError> {
    if session.change_stamp().ok() != Some(stamp) {
        return Ok(Applied::ProjectChanged);
    }
    let patched = match detected.command {
        Some(command) => Some(Box::new(session.execute(command)?)),
        None => None,
    };
    let mut summary = detected.summary;
    summary.title_block = title_block_offer(session, detected.blocks).unwrap_or_else(|error| {
        tracing::warn!("no title block offer: {error}");
        None
    });
    Ok(Applied::Done { patched, summary })
}

/// Takes over what the title block offers (A.12, FR-DOC-08): stores the title block of each
/// sheet of `blocks` and the settings of `chosen` as one undo step, and reads the pending
/// proposals again with a new general tolerance. Settings that equal the project's or cannot
/// be resolved are left out. With nothing to change the patch is empty and no undo step is
/// made.
pub fn take_over(
    session: &mut AppSession,
    blocks: &[DetectedTitleBlock],
    chosen: &[TakeOver],
) -> Result<TitleBlockTaken, CommandError> {
    let tables = TableSet::shipped_shared().map_err(tables_unavailable)?;
    let before = general_key(session)?;
    let custom = session.custom_tables()?;
    let project = session.project().ok_or(CommandError::NoProject)?;
    let command = take_over_command(
        project,
        blocks,
        chosen,
        tables,
        custom.iter().map(|(id, text)| (id.as_str(), text.as_str())),
    )
    .unwrap_or(Command::Batch {
        commands: Vec::new(),
    });
    let patched = session.execute(command)?;
    Ok(TitleBlockTaken {
        patched,
        general_offer: offer_since(session, &before)?,
    })
}

/// Starts auto detect on `scope` as a background job (FR-REC-03) and returns its ID at once.
/// Progress follows as `job-progress`, the end as `detection-finished`. The proposals go into
/// the review queue as one undo step; nothing is accepted (ADR 0006).
#[tauri::command]
#[specta::specta]
pub async fn start_detection(app: AppHandle, scope: DetectionScope) -> Result<JobId, CommandError> {
    let tiles = tile_service(&app.state::<TileState>())?;
    let basis = with_session(app.clone(), move |_, session| basis(session, &tiles, scope)).await?;
    let job_app = app.clone();
    job::spawn(&app, "dimo-detect", move |id, cancel| {
        let mut basis = basis;
        // Loading the OCR engine reads the models: on the job thread, not in the command.
        basis.ocr = ocr_engine(&job_app);
        let outcome = run_job(&job_app, &basis, id, cancel);
        emit(&job_app, &DetectionFinished { id, outcome });
    })
}

/// The OCR engine if the user turned OCR on and it may be used (A.30, [`crate::ocr`]).
fn ocr_engine(app: &AppHandle) -> Option<Arc<dyn OcrEngine>> {
    let settings = app.state::<crate::settings::SettingsState>();
    let enabled = settings.get().ocr;
    let config_dir = settings.config_dir();
    app.state::<crate::ocr::OcrState>()
        .engine(enabled, config_dir.as_deref())
}

fn run_job(
    app: &AppHandle,
    basis: &DetectionBasis,
    id: JobId,
    cancel: &AtomicBool,
) -> DetectionOutcome {
    let started = std::time::Instant::now();
    let mut progress = |fraction: f64, message: &str| job::progress(app, id, fraction, message);
    let found = match detect(basis, cancel, &mut progress) {
        Ok(found) => found,
        Err(JobStop::Cancelled) => return DetectionOutcome::Cancelled,
        Err(JobStop::Failed(error)) => {
            tracing::warn!("detection failed: {error}");
            return DetectionOutcome::Failed { error };
        }
    };
    tracing::info!(
        millis = started.elapsed().as_millis(),
        sheets = basis.sheets.len(),
        proposals = found.summary.added,
        "detection"
    );
    // A cancel that came during the last step still proposes nothing.
    if cancel.load(Ordering::SeqCst) {
        return DetectionOutcome::Cancelled;
    }
    let state = app.state::<SessionState>();
    let mut session = state.lock();
    match apply(&mut session, basis.stamp, found) {
        Ok(Applied::Done { patched, summary }) => {
            if let Some(patched) = patched {
                emit_patched(app, *patched);
            }
            DetectionOutcome::Done { summary }
        }
        Ok(Applied::ProjectChanged) => DetectionOutcome::ProjectChanged,
        Err(error) => {
            tracing::warn!("cannot add the proposals: {error}");
            DetectionOutcome::Failed { error }
        }
    }
}

/// Takes over the title block of a detection run (FR-DOC-08): `blocks` as the run offered them
/// and the settings the user ticked, as one undo step. Also sent as `project-patched`.
#[tauri::command]
#[specta::specta]
pub async fn take_over_title_block(
    app: AppHandle,
    blocks: Vec<DetectedTitleBlock>,
    chosen: Vec<TakeOver>,
) -> Result<TitleBlockTaken, CommandError> {
    with_session(app, move |app, session| {
        let mut taken = take_over(session, &blocks, &chosen)?;
        taken.patched = emit_patched(app, taken.patched);
        Ok(taken)
    })
    .await
}

#[cfg(test)]
mod tests {
    use dimo_core::confidence::Permille;
    use dimo_core::geometry::{OrientedBox, Point, Rect, Size};
    use dimo_core::{DrawingRevision, ProjectInfo, RevisionId, Sha256Hex, Sheet, Timestamp};
    use dimo_pdf::{PdfError, RgbaImage, SourceKind};
    use dimo_vision::fake::paint;
    use dimo_vision::{FakeItem, FakeOcr, GrayImage, Recognized};

    use super::*;

    const SIZE: Size = Size {
        width: 842.0,
        height: 595.0,
    };

    /// Texts of the scan: text, center in sheet space, engine confidence.
    const PRINTED: [(&str, f64, f64, u16); 3] = [
        ("Ø12 H7", 120.0, 100.0, 960),
        ("25 ±0.1", 400.0, 300.0, 500),
        ("R5", 700.0, 450.0, 990),
    ];

    fn items() -> Vec<FakeItem> {
        PRINTED
            .iter()
            .map(|&(text, x, y, confidence)| {
                #[allow(clippy::cast_precision_loss, reason = "short texts")]
                let width = 6.0 * text.chars().count() as f64;
                FakeItem {
                    text: text.to_owned(),
                    region: OrientedBox {
                        center: Point { x, y },
                        size: Size {
                            width,
                            height: 10.0,
                        },
                        angle: 0.0,
                    },
                    confidence: Permille::saturating(confidence),
                }
            })
            .collect()
    }

    /// A one sheet drawing that draws the items as the gray codes `FakeOcr` reads. It says it
    /// is a PDF page with text as curves: such a page is read without scan cleaning, which
    /// would turn the gray codes black (scans are covered in `dimo_detect::pipeline::ocr`).
    #[derive(Debug)]
    struct Scan {
        hash: Sha256Hex,
        items: Vec<FakeItem>,
    }

    impl RasterSource for Scan {
        fn kind(&self) -> SourceKind {
            SourceKind::Image
        }
        fn content_hash(&self) -> &Sha256Hex {
            &self.hash
        }
        fn sheet_count(&self) -> usize {
            1
        }
        fn sheet_size(&self, sheet: usize) -> Result<Size, PdfError> {
            if sheet == 0 {
                Ok(SIZE)
            } else {
                Err(PdfError::SheetOutOfRange {
                    index: sheet,
                    count: 1,
                })
            }
        }
        fn render_region(
            &self,
            sheet: usize,
            region: Rect,
            zoom: f64,
        ) -> Result<RgbaImage, PdfError> {
            self.sheet_size(sheet)?;
            #[allow(
                clippy::cast_sign_loss,
                clippy::cast_possible_truncation,
                reason = "test sizes"
            )]
            let (w, h) = (
                (region.size.width * zoom).round() as u32,
                (region.size.height * zoom).round() as u32,
            );
            // Into pixels of the region, then painted.
            let local: Vec<FakeItem> = self
                .items
                .iter()
                .map(|item| {
                    let b = item.region;
                    FakeItem {
                        region: OrientedBox {
                            center: Point {
                                x: (b.center.x - region.origin.x) * zoom,
                                y: (b.center.y - region.origin.y) * zoom,
                            },
                            size: Size {
                                width: b.size.width * zoom,
                                height: b.size.height * zoom,
                            },
                            angle: b.angle,
                        },
                        ..item.clone()
                    }
                })
                .collect();
            let gray: GrayImage = paint(w, h, &local);
            let pixels = gray.pixels().flat_map(|p| [p.0[0], p.0[0], p.0[0], 255]);
            Ok(RgbaImage::from_raw(w, h, pixels.collect()).unwrap())
        }
        fn sheet_kind(&self, _sheet: usize) -> Result<SheetKind, PdfError> {
            Ok(SheetKind::VectorOutlined)
        }
    }

    /// An engine that cannot read anything.
    #[derive(Debug)]
    struct Broken;

    impl OcrEngine for Broken {
        fn name(&self) -> &'static str {
            "broken"
        }
        fn model_version(&self) -> &'static str {
            "0"
        }
        fn detect(&self, _image: &GrayImage) -> Result<Vec<OrientedBox>, OcrError> {
            Err(OcrError::Engine("no model".to_owned()))
        }
        fn recognize(
            &self,
            _image: &GrayImage,
            _boxes: &[OrientedBox],
        ) -> Result<Vec<Recognized>, OcrError> {
            Err(OcrError::Engine("no model".to_owned()))
        }
    }

    fn basis(ocr: Option<Arc<dyn OcrEngine>>) -> DetectionBasis {
        let id = SheetId::from_uuid(uuid::Uuid::from_u128(1));
        let sheet = Sheet::new(id, 0, SIZE, SheetKind::VectorOutlined);
        let project = Project::new(
            ProjectInfo::default(),
            DrawingRevision {
                id: RevisionId::from_uuid(uuid::Uuid::from_u128(2)),
                label: String::new(),
                file_name: "outlined.pdf".into(),
                sha256: Sha256Hex::parse(&"0".repeat(64)).unwrap(),
                source: DrawingSource::Pdf,
                imported_at: Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
                sheets: vec![sheet.clone()],
            },
        );
        DetectionBasis {
            project,
            document: None,
            source: Some(Arc::new(Scan {
                hash: Sha256Hex::parse(&"1".repeat(64)).unwrap(),
                items: items(),
            })),
            ocr,
            sheets: vec![DocumentSheet::of(&sheet)],
            custom_tables: Vec::new(),
            stamp: ChangeStamp::TEST,
        }
    }

    fn run(basis: &DetectionBasis) -> Detected {
        detect(basis, &AtomicBool::new(false), &mut |_, _| {}).unwrap()
    }

    // A.30: a sheet without PDF text is read by OCR when the switch is on and the engine loads.
    #[test]
    fn a_sheet_without_pdf_text_is_read_by_ocr_when_an_engine_is_given() {
        let engine: Arc<dyn OcrEngine> = Arc::new(FakeOcr::new(items()));
        let found = run(&basis(Some(engine)));
        let sheet = &found.summary.sheets[0];
        assert!(sheet.ocr && sheet.has_text, "{sheet:?}");
        assert_eq!(found.summary.added, 3, "{:?}", found.summary);
        assert!(found.command.is_some());
    }

    #[test]
    fn without_an_engine_a_sheet_without_pdf_text_has_no_text() {
        let found = run(&basis(None));
        let sheet = &found.summary.sheets[0];
        assert!(!sheet.ocr && !sheet.has_text, "{sheet:?}");
        assert_eq!(found.summary.added, 0);
        assert!(found.command.is_none());
    }

    #[test]
    fn a_failing_engine_leaves_the_sheet_without_text_and_the_run_goes_on() {
        let found = run(&basis(Some(Arc::new(Broken))));
        let sheet = &found.summary.sheets[0];
        assert!(!sheet.ocr && !sheet.has_text, "{sheet:?}");
        assert_eq!(found.summary.added, 0);
    }

    #[test]
    fn a_cancelled_run_with_ocr_stops() {
        let engine: Arc<dyn OcrEngine> = Arc::new(FakeOcr::new(items()));
        let stopped = detect(&basis(Some(engine)), &AtomicBool::new(true), &mut |_, _| {});
        assert!(matches!(stopped, Err(JobStop::Cancelled)));
    }
}
