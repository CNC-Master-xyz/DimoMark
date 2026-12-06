//! Drawing revisions (A.20, FR-RVC-01 to FR-RVC-04): import a new revision of the drawing,
//! compare it with the current one, carry the characteristics over, and walk through what
//! changed.
//!
//! # Import
//!
//! [`start_revision_import`] asks for the file of the new revision (PDF or image) and starts a
//! job ([`crate::job`]) that reads it, extracts the text of every sheet of both revisions,
//! pairs and aligns the sheets, renders the raster difference and builds the
//! [`RevisionPlan`] (`dimo_detect::revision`). The job ends with one [`RevisionImportFinished`]
//! event; the plan waits in [`RevisionState`] for the user. [`pair_revision_sheets`] plans again
//! with sheet pairs the user corrected, [`apply_revision_import`] turns the plan into one undo
//! step ([`dimo_detect::revision::import_command`]) and saves the project at once, because the
//! autosave journal does not carry drawing files. [`discard_revision_import`] drops it.
//!
//! # Comparison
//!
//! [`revision_comparison`] opens the revision before the current one next to it, with the
//! sheet pairs, their alignment and the changed regions (FR-RVC-02); the frontend lays the two
//! over each other. Right after an import the regions of its plan are used, else the raster
//! difference is computed again. [`resolve_revision_change`] accepts the new reading of a
//! changed characteristic or keeps the old values (FR-RVC-03). Switching the current revision
//! and removing an unused one are document commands (`set_current_revision`,
//! `remove_revision`) sent through `execute`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use dimo_core::characteristic::{FieldValue, RevisionState as CharRevisionState};
use dimo_core::proposal::BalloonPlacement;
use dimo_core::{CharId, Command, Language, RevisionId, Sha256Hex};
use dimo_detect::revision::{
    PlanInput, RevisionPlan, SheetPairing, SheetText, accept_change_values, duplicate_pairing,
    import_command, pair_sheets, plan_revision, raster_regions, sheet_text,
};
use dimo_io::project::{ImportedDrawing, read_drawing};
use dimo_pdf::compare::DiffOptions;
use dimo_pdf::{RasterOpener, RasterSource};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_specta::Event;

use crate::dialogs::{self, DevOverride};
use crate::ipc::{CommandError, DocumentInfo, JobId, RejectReason, tile_service};
use crate::job::{self, JobStop};
use crate::project::{DRAWING_FILTER, emit, emit_patched, with_session};
use crate::session::{AppSession, ProjectPatched, RevisionBasis};
use crate::tiles::TileState;

/// What the import dialog shows: the plan of a finished comparison job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct RevisionImportView {
    /// The job that built the plan; names the import in the other commands.
    pub job: JobId,
    /// File name of the new revision.
    pub file_name: String,
    /// Number of sheets of the current revision, for the pairing choices.
    pub old_sheet_count: u32,
    /// What the import would do.
    pub plan: RevisionPlan,
}

/// How a revision comparison job ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RevisionJobOutcome {
    /// The plan is ready; nothing changed yet.
    Ready {
        /// The plan.
        import: Box<RevisionImportView>,
    },
    /// The file could not be read or compared; nothing changed.
    Failed {
        /// Why.
        error: CommandError,
    },
    /// Cancelled with `cancel_job`; nothing changed.
    Cancelled,
}

/// A revision comparison job ended. Event `revision-import-finished`, once per job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "snake_case")]
pub struct RevisionImportFinished {
    /// The job.
    pub id: JobId,
    /// Result.
    pub outcome: RevisionJobOutcome,
}

/// The revision before the current one, laid over it (FR-RVC-02).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct RevisionComparison {
    /// The revision compared with.
    pub old_revision: RevisionId,
    /// The current revision.
    pub new_revision: RevisionId,
    /// The drawing of the old revision, registered in the tile service until the comparison
    /// is closed.
    pub old_drawing: DocumentInfo,
    /// One entry per sheet of the current revision: its old sheet, alignment and changed
    /// regions.
    pub pairs: Vec<SheetPairing>,
}

/// A comparison job's result while the user looks at it.
struct PendingImport {
    job: JobId,
    file_name: String,
    basis: RevisionBasis,
    drawing: ImportedDrawing,
    new_source: Arc<dyn RasterSource>,
    newly_opened: bool,
    old_text: Vec<SheetText>,
    new_text: Vec<SheetText>,
    plan: RevisionPlan,
}

impl std::fmt::Debug for PendingImport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingImport")
            .field("job", &self.job)
            .field("file_name", &self.file_name)
            .finish_non_exhaustive()
    }
}

impl PendingImport {
    fn view(&self) -> RevisionImportView {
        RevisionImportView {
            job: self.job,
            file_name: self.file_name.clone(),
            old_sheet_count: self
                .basis
                .project
                .current_revision()
                .map_or(0, |r| u32::try_from(r.sheets.len()).unwrap_or(u32::MAX)),
            plan: self.plan.clone(),
        }
    }
}

/// The open comparison: the old drawing it registered in the tile service.
#[derive(Debug)]
struct OpenComparison {
    key: Sha256Hex,
    newly_opened: bool,
}

/// The pairs of the last applied import, reused by the comparison of the same two revisions.
#[derive(Debug)]
struct AppliedPairs {
    old: RevisionId,
    new: RevisionId,
    pairs: Vec<SheetPairing>,
}

#[derive(Debug, Default)]
struct Inner {
    pending: Option<PendingImport>,
    comparison: Option<OpenComparison>,
    applied: Option<AppliedPairs>,
}

/// Revision imports and comparisons of the window (managed state).
#[derive(Debug, Default)]
pub struct RevisionState {
    inner: Mutex<Inner>,
}

impl RevisionState {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reads the new revision and builds the plan (the job's work, without Tauri). Checks
/// `cancel` between steps; a source this call opened is given back on every failure.
pub fn prepare(
    mut basis: RevisionBasis,
    bytes: Vec<u8>,
    file_name: &str,
    opener: &dyn RasterOpener,
    job_id: JobId,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f64, &str),
) -> Result<(RevisionImportView, PendingImportHandle), JobStop> {
    progress(0.05, "read");
    let (drawing, read) =
        read_drawing(bytes, file_name, opener, &mut basis.env).map_err(CommandError::from)?;
    let release = |stop: JobStop| {
        if read.newly_opened {
            opener.release(&read.source.render_key());
        }
        stop
    };
    let checked = |progress_at: f64, step: &str, p: &mut dyn FnMut(f64, &str)| {
        if cancel.load(Ordering::SeqCst) {
            return Err(JobStop::Cancelled);
        }
        p(progress_at, step);
        Ok(())
    };
    let texts = (|| {
        checked(0.15, "text", progress)?;
        let old_text = texts_of(basis.source.as_ref())?;
        let new_text = texts_of(read.source.as_ref())?;
        checked(0.4, "compare", progress)?;
        Ok::<_, JobStop>((old_text, new_text))
    })();
    let (old_text, new_text) = texts.map_err(release)?;
    let plan = build_plan(
        &basis,
        &drawing,
        read.source.as_ref(),
        &old_text,
        &new_text,
        None,
        job_id,
    )
    .map_err(|e| release(e.into()))?;
    if cancel.load(Ordering::SeqCst) {
        return Err(release(JobStop::Cancelled));
    }
    progress(1.0, "done");
    let pending = PendingImport {
        job: job_id,
        file_name: file_name.to_owned(),
        basis,
        drawing,
        new_source: read.source,
        newly_opened: read.newly_opened,
        old_text,
        new_text,
        plan,
    };
    Ok((pending.view(), PendingImportHandle(pending)))
}

/// A prepared import, handed from [`prepare`] to the state of the window.
pub struct PendingImportHandle(PendingImport);

impl std::fmt::Debug for PendingImportHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl PendingImportHandle {
    /// Plans again with sheet pairs `pairing` (entry `i`: the old sheet index of new sheet
    /// `i`, `null` for none).
    pub fn replan(&mut self, pairing: &[Option<u32>]) -> Result<RevisionImportView, CommandError> {
        if let Some(old) = duplicate_pairing(pairing) {
            return Err(CommandError::Rejected {
                reason: RejectReason::DuplicateSheetPairing,
                message: format!(
                    "old sheet {} is paired with more than one new sheet",
                    old + 1
                ),
            });
        }
        let p = &mut self.0;
        p.plan = build_plan(
            &p.basis,
            &p.drawing,
            p.new_source.as_ref(),
            &p.old_text,
            &p.new_text,
            Some(pairing),
            p.job,
        )?;
        Ok(p.view())
    }

    /// Applies the plan to `session` as one undo step, with `label` as the revision label.
    pub fn apply(
        &self,
        session: &mut AppSession,
        label: &str,
    ) -> Result<ProjectPatched, CommandError> {
        let p = &self.0;
        let project = session.project().ok_or(CommandError::NoProject)?;
        let mut revision = p.drawing.revision.clone();
        label.trim().clone_into(&mut revision.label);
        let command = import_command(project, &p.plan, revision);
        session.import_revision(p.basis.stamp, p.drawing.bytes.clone(), command)
    }

    /// The plan.
    pub fn plan(&self) -> &RevisionPlan {
        &self.0.plan
    }

    /// Gives the new drawing back to `opener` if this import opened it and it is not the
    /// drawing on screen (`shown`).
    pub fn release(self, opener: &dyn RasterOpener, shown: Option<Sha256Hex>) {
        let key = self.0.new_source.render_key();
        if self.0.newly_opened && shown != Some(key) {
            opener.release(&key);
        }
    }
}

fn texts_of(source: &dyn RasterSource) -> Result<Vec<SheetText>, CommandError> {
    (0..source.sheet_count())
        .map(|i| sheet_text(source, i).map_err(CommandError::from))
        .collect()
}

fn build_plan(
    basis: &RevisionBasis,
    drawing: &ImportedDrawing,
    new_source: &dyn RasterSource,
    old_text: &[SheetText],
    new_text: &[SheetText],
    pairing: Option<&[Option<u32>]>,
    job_id: JobId,
) -> Result<RevisionPlan, CommandError> {
    let old = basis
        .project
        .current_revision()
        .ok_or(CommandError::NoProject)?;
    let pairs = pair_sheets(old, old_text, &drawing.revision, new_text, pairing);
    let raster = raster_regions(
        basis.source.as_ref(),
        new_source,
        &pairs,
        &DiffOptions::default(),
    )?;
    let interpreter = crate::recognition::interpreter(&basis.target);
    let input = PlanInput {
        project: &basis.project,
        revision: &drawing.revision,
        old_text,
        new_text,
        interpreter: interpreter.as_ref(),
        job_id: Some(job_id.0),
    };
    Ok(plan_revision(&input, pairs, &raster))
}

fn pending_or_refuse(inner: &mut Inner, job: JobId) -> Result<PendingImportHandle, CommandError> {
    match inner.pending.take() {
        Some(p) if p.job == job => Ok(PendingImportHandle(p)),
        other => {
            inner.pending = other;
            Err(CommandError::Rejected {
                reason: RejectReason::InvalidRevision,
                message: format!("no revision import {} is waiting", job.0),
            })
        }
    }
}

/// Drops a waiting import and gives its drawing back to the tile service.
fn drop_pending(app: &AppHandle, shown: Option<Sha256Hex>) {
    let pending = app.state::<RevisionState>().lock().pending.take();
    if let (Some(p), Ok(tiles)) = (pending, tile_service(&app.state::<TileState>())) {
        PendingImportHandle(p).release(tiles.as_ref(), shown);
    }
}

/// Asks for the file of a new drawing revision (PDF, JPEG, PNG or TIFF) and starts comparing it
/// with the current revision as a background job (FR-RVC-01). Returns `null` if the dialog was
/// cancelled, else the job ID; progress follows as `job-progress`, the plan as
/// `revision-import-finished`. Changes nothing; an import still waiting is dropped.
#[tauri::command]
#[specta::specta]
pub async fn start_revision_import(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<Option<JobId>, CommandError> {
    let tiles = tile_service(&app.state::<TileState>())?;
    with_session(app.clone(), |_, session| session.change_stamp().map(|_| ())).await?;
    let Some(path) = dialogs::pick_file(&window, DRAWING_FILTER, DevOverride::NewRevision).await
    else {
        return Ok(None);
    };
    let basis = with_session(app.clone(), |_, session| session.revision_basis()).await?;
    let shown = Some(basis.target.drawing);
    drop_pending(&app, shown);
    let job_app = app.clone();
    let id = job::spawn(&app, "dimo-revision", move |id, cancel| {
        let outcome = run_job(&job_app, &tiles, basis, &path, id, cancel);
        emit(&job_app, &RevisionImportFinished { id, outcome });
    })?;
    Ok(Some(id))
}

fn run_job(
    app: &AppHandle,
    tiles: &Arc<dimo_pdf::tiles::TileService>,
    basis: RevisionBasis,
    path: &PathBuf,
    id: JobId,
    cancel: &AtomicBool,
) -> RevisionJobOutcome {
    let started = std::time::Instant::now();
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return RevisionJobOutcome::Failed {
                error: CommandError::io(path, &error),
            };
        }
    };
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut progress = |fraction: f64, message: &str| job::progress(app, id, fraction, message);
    match prepare(
        basis,
        bytes,
        &file_name,
        tiles.as_ref(),
        id,
        cancel,
        &mut progress,
    ) {
        Ok((import, handle)) => {
            tracing::info!(
                millis = started.elapsed().as_millis(),
                counts = ?import.plan.counts,
                "revision comparison"
            );
            app.state::<RevisionState>().lock().pending = Some(handle.0);
            RevisionJobOutcome::Ready {
                import: Box::new(import),
            }
        }
        Err(JobStop::Cancelled) => RevisionJobOutcome::Cancelled,
        Err(JobStop::Failed(error)) => {
            tracing::warn!("revision comparison of {} failed: {error}", path.display());
            RevisionJobOutcome::Failed { error }
        }
    }
}

/// Plans the waiting import `job` again with corrected sheet pairs: entry `i` is the sheet
/// index of the current revision that new sheet `i` is compared with, `null` for none.
#[tauri::command]
#[specta::specta]
pub async fn pair_revision_sheets(
    app: AppHandle,
    job: JobId,
    pairing: Vec<Option<u32>>,
) -> Result<RevisionImportView, CommandError> {
    crate::ipc::blocking(move || {
        let state = app.state::<RevisionState>();
        let mut handle = pending_or_refuse(&mut state.lock(), job)?;
        let view = handle.replan(&pairing);
        state.lock().pending = Some(handle.0);
        view
    })
    .await
}

/// Imports the waiting revision `job` with `label` as one undo step (FR-RVC-01, FR-RVC-03) and
/// saves the project right after, asking for a file if it has none. Returns whether it was
/// saved; the import stays either way. Refused with `invalid_revision` if the project changed
/// since the comparison.
#[tauri::command]
#[specta::specta]
pub async fn apply_revision_import(
    app: AppHandle,
    window: WebviewWindow,
    job: JobId,
    label: String,
) -> Result<bool, CommandError> {
    let handle = {
        let state = app.state::<RevisionState>();
        let mut inner = state.lock();
        pending_or_refuse(&mut inner, job)?
    };
    let applied = with_session(app.clone(), move |app, session| {
        let old = session.project().map(|p| p.current_revision);
        let result = handle.apply(session, &label);
        let shown = session.drawing_key();
        match result {
            Ok(patched) => {
                emit_patched(app, patched);
                let plan = handle.plan();
                app.state::<RevisionState>().lock().applied = old.map(|old| AppliedPairs {
                    old,
                    new: plan.new_revision,
                    pairs: plan.pairs.clone(),
                });
                Ok(())
            }
            Err(error) => {
                if let Ok(tiles) = tile_service(&app.state::<TileState>()) {
                    handle.release(tiles.as_ref(), shown);
                }
                Err(error)
            }
        }
    })
    .await;
    applied?;
    crate::project::save_project(app, window).await
}

/// Drops the waiting import `job`; nothing changes. Unknown jobs are ignored.
#[tauri::command]
#[specta::specta]
pub async fn discard_revision_import(app: AppHandle, job: JobId) -> Result<(), CommandError> {
    let shown = with_session(app.clone(), |_, session| Ok(session.drawing_key())).await?;
    let waiting = app
        .state::<RevisionState>()
        .lock()
        .pending
        .as_ref()
        .is_some_and(|p| p.job == job);
    if waiting {
        drop_pending(&app, shown);
    }
    Ok(())
}

/// Opens the comparison of the current revision with the one before it (FR-RVC-02): the old
/// drawing in the tile service, the sheet pairs, alignments and changed regions. `null` if the
/// project has one revision only.
#[tauri::command]
#[specta::specta]
pub async fn revision_comparison(
    app: AppHandle,
) -> Result<Option<RevisionComparison>, CommandError> {
    close_comparison(&app).await?;
    let found = with_session(app.clone(), |_, session| {
        let project = session.project().ok_or(CommandError::NoProject)?;
        let new_id = project.current_revision;
        let Some(at) = project.revisions.iter().position(|r| r.id == new_id) else {
            return Ok(None);
        };
        let other = if at > 0 { at - 1 } else { at + 1 };
        let Some(old_revision) = project.revisions.get(other).cloned() else {
            return Ok(None);
        };
        let new_revision = project.revisions[at].clone();
        let old = session.revision_source(old_revision.id)?;
        let new = session.revision_source(new_id)?;
        Ok(Some((old_revision, new_revision, old, new.source)))
    })
    .await?;
    let Some((old_revision, new_revision, old, new_source)) = found else {
        return Ok(None);
    };
    let state = app.state::<RevisionState>();
    state.lock().comparison = Some(OpenComparison {
        key: old.source.render_key(),
        newly_opened: old.newly_opened,
    });
    let applied = {
        let inner = state.lock();
        inner
            .applied
            .as_ref()
            .filter(|a| a.old == old_revision.id && a.new == new_revision.id)
            .map(|a| a.pairs.clone())
    };
    let old_drawing = DocumentInfo::of(old.source.as_ref(), &old_revision.file_name)?;
    let (old_id, new_id) = (old_revision.id, new_revision.id);
    let pairs = match applied {
        Some(pairs) => pairs,
        None => {
            crate::ipc::blocking(move || {
                let old_text = texts_of(old.source.as_ref())?;
                let new_text = texts_of(new_source.as_ref())?;
                let mut pairs =
                    pair_sheets(&old_revision, &old_text, &new_revision, &new_text, None);
                let raster = raster_regions(
                    old.source.as_ref(),
                    new_source.as_ref(),
                    &pairs,
                    &DiffOptions::default(),
                )?;
                for (pair, regions) in pairs.iter_mut().zip(raster) {
                    pair.changed_regions = regions;
                }
                Ok(pairs)
            })
            .await?
        }
    };
    Ok(Some(RevisionComparison {
        old_revision: old_id,
        new_revision: new_id,
        old_drawing,
        pairs,
    }))
}

/// Closes the comparison and gives its old drawing back to the tile service.
#[tauri::command]
#[specta::specta]
pub async fn close_revision_comparison(app: AppHandle) -> Result<(), CommandError> {
    close_comparison(&app).await
}

async fn close_comparison(app: &AppHandle) -> Result<(), CommandError> {
    let Some(open) = app.state::<RevisionState>().lock().comparison.take() else {
        return Ok(());
    };
    let shown = with_session(app.clone(), |_, session| Ok(session.drawing_key())).await?;
    if open.newly_opened
        && shown != Some(open.key)
        && let Ok(tiles) = tile_service(&app.state::<TileState>())
    {
        tiles.close_document(&open.key);
    }
    Ok(())
}

/// Settles a characteristic the import marked as changed (FR-RVC-03): `accept` reads its source
/// region on the current revision again and takes the new values (text, nominal, limits, fit,
/// derivation and so on); otherwise the old values stay. Either way its revision state becomes
/// `unchanged`. One undo step, also sent as `project-patched`.
#[tauri::command]
#[specta::specta]
pub async fn resolve_revision_change(
    app: AppHandle,
    id: CharId,
    accept: bool,
) -> Result<ProjectPatched, CommandError> {
    let tiles = tile_service(&app.state::<TileState>())?;
    with_session(app, move |app, session| {
        let values = if accept {
            new_reading(session, &tiles, id)?
        } else {
            vec![FieldValue::RevisionState(CharRevisionState::Unchanged)]
        };
        Ok(emit_patched(
            app,
            session.execute(Command::UpdateFields {
                ids: vec![id],
                values,
            })?,
        ))
    })
    .await
}

/// The values box select reads at the source region of `id` on the current revision.
fn new_reading(
    session: &AppSession,
    tiles: &dimo_pdf::tiles::TileService,
    id: CharId,
) -> Result<Vec<FieldValue>, CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let c = project
        .characteristic(id)
        .ok_or(dimo_core::CommandError::UnknownCharacteristic(id))?;
    let refuse = |message: &str| CommandError::Rejected {
        reason: RejectReason::InvalidProposal,
        message: message.to_owned(),
    };
    let sheet = dimo_detect::sheet_of(project, c)
        .ok_or_else(|| refuse("the characteristic has no balloon on the drawing"))?;
    let source = c
        .sources
        .iter()
        .find(|s| s.sheet == sheet)
        .ok_or_else(|| refuse("the characteristic has no source region on its sheet"))?;
    let placement = project.balloons_of(id).find(|b| b.sheet == sheet).map_or(
        BalloonPlacement {
            position: source.region.center,
            anchor: source.region.center,
        },
        |b| BalloonPlacement {
            position: b.position,
            anchor: b.anchor,
        },
    );
    let target = session.recognition_target(sheet)?;
    // The explanation is not used here, so its language does not matter.
    let views = crate::recognition::propose(
        tiles,
        &target,
        sheet,
        source.region,
        placement,
        Language::En,
    )?;
    let reading = views
        .first()
        .ok_or_else(|| refuse("no text found at the source region on the new revision"))?;
    Ok(accept_change_values(&reading.proposal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_import_is_found_by_its_job_only() {
        let mut inner = Inner::default();
        assert!(matches!(
            pending_or_refuse(&mut inner, JobId(3)),
            Err(CommandError::Rejected {
                reason: RejectReason::InvalidRevision,
                ..
            })
        ));
    }
}
