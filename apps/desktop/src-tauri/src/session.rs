//! The open project of the app window and its IPC payloads (T1.5, 05 Architecture principle 1).
//!
//! [`AppSession`] holds at most one open project: the [`ProjectSession`] from `dimo-io` (document,
//! undo history, journal and the lock that keeps other instances away), and the drawing opened
//! in the tile service. It has no Tauri types, so tests drive it directly; `project.rs` wraps it in
//! commands and events.
//!
//! # The open drawing
//!
//! Opening or creating a project takes the tile service and registers the drawing there. The
//! open project keeps that handle, and every change (command, undo, redo, image edit, a new or
//! another current drawing revision) leaves the registered drawing as the project says it is
//! drawn (R.20, A.20): a [`ProjectPatched`] whose
//! `drawing` is set tells the frontend to show the new one. Callers never sync the drawing.
//!
//! # What the frontend receives
//!
//! - [`ProjectLoaded`] when a project is created, opened, restored or closed: a full
//!   [`ProjectSnapshot`] or `null`. `session` increases with every load or close.
//! - [`ProjectPatched`] after every command, undo and redo that changed something: the
//!   [`Patch`] and a `revision` that increases by one per patch within a session.
//! - [`ProjectStatusChanged`] after save and when the autosave state changes.
//!
//! The frontend applies them in one place (`src/lib/stores/project.svelte.ts`). A patch whose
//! revision does not follow the last one makes it fetch the full state again.
//!
//! # Autosave (NFR-REL-01, D-28)
//!
//! The journal is written after every command, undo and redo, and by a 30 s timer that retries
//! failed writes. A saved project journals next to its file. A new project journals against an
//! autosave base file in `<app data>/autosave/` ([`dimo_io::autosave`]); after a crash
//! [`AppSession::recover_unsaved`] restores it at the next start.

mod open;
mod payload;
mod reads;
mod revision;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dimo_core::{Command, Environment, ImageEdit, Patch, ProjectInfo, Sha256Hex};
use dimo_io::autosave;
use dimo_io::lock::LockOwner;
use dimo_io::project::{
    AutosaveTarget, CreatedProject, Layout, NewProject, ProjectFile, ProjectSession,
    create_from_drawing, create_from_drawing_file, open_drawing, open_unsaved,
};
use dimo_pdf::RasterSource;
use dimo_pdf::tiles::TileService;
use dimo_report::issue::IssueDefaults;

use crate::env::DesktopEnvironment;
use crate::ipc::{AutosaveReason, CommandError, DocumentInfo};
use open::{OpenProject, OpenedDrawing, same_file};
pub use payload::{
    Autosave, CloseRequested, ExportSnapshot, ExportStart, ImageEditOutcome, IssuePending,
    OpenNotice, ProjectLoaded, ProjectPatched, ProjectSnapshot, ProjectStatus,
    ProjectStatusChanged, RecognitionTarget,
};
pub use revision::{ChangeStamp, RevisionBasis};

/// The project state of the app window. See the module docs.
#[derive(Debug)]
pub struct AppSession {
    env: DesktopEnvironment,
    /// Company name of the app settings, the report info of new projects starts with it.
    company_name: String,
    autosave_dir: Option<PathBuf>,
    session: u32,
    open: Option<OpenProject>,
    /// Notice of a project restored at startup, before the frontend listened to events.
    pending_notice: Option<OpenNotice>,
}

impl AppSession {
    /// A session without a project. New projects journal in `autosave_dir`; without one they
    /// are not protected before their first save.
    pub fn new(autosave_dir: Option<PathBuf>) -> Self {
        Self {
            env: DesktopEnvironment::new(),
            company_name: String::new(),
            autosave_dir,
            session: 0,
            open: None,
            pending_notice: None,
        }
    }

    /// Sets the audit user name (D-27, for the settings view of T1.9).
    pub fn set_user_name(&mut self, name: &str) {
        self.env.set_user_name(name);
    }

    /// Sets the company name that new projects start with in their report info (M3 decision 15).
    pub fn set_company_name(&mut self, name: &str) {
        name.trim().clone_into(&mut self.company_name);
    }

    /// What report issuing fills in (M3 decision 15, T3.9): the company name of the app
    /// settings, the audit user (D-27) as inspector and today's local date. The rules that use
    /// them are in `dimo_report::issue`.
    pub fn issue_defaults(&self) -> IssueDefaults {
        IssueDefaults {
            company_name: self.company_name.clone(),
            inspector: self.env.user_name(),
            today: self.env.local_date(),
        }
    }

    /// The audit user name.
    pub fn user_name(&self) -> String {
        self.env.user_name()
    }

    /// The current state for a frontend that just started listening. Hands out the notice of
    /// a project restored at startup once.
    pub fn state(&mut self) -> ProjectLoaded {
        ProjectLoaded {
            session: self.session,
            snapshot: self.open.as_mut().map(OpenProject::snapshot),
            notice: self.pending_notice.take(),
        }
    }

    /// The session number: increases with every load or close.
    pub fn session(&self) -> u32 {
        self.session
    }

    /// True if a project is open.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// True if closing would lose changes, so the user must be asked first.
    pub fn has_unsaved_changes(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.project.is_modified())
    }

    /// True if the open project has a file, so `save` needs no file dialog.
    pub fn has_file(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.path().is_some())
    }

    /// The file (or folder) of the open project, `None` without a project or before the first
    /// save. For the recent projects list (T3.16).
    pub fn file_path(&self) -> Option<PathBuf> {
        self.open
            .as_ref()
            .and_then(OpenProject::path)
            .map(Path::to_path_buf)
    }

    /// Suggested file name for "save as": the project file name, else the drawing name with the
    /// project extension.
    pub fn suggested_file_name(&self) -> String {
        if let Some(name) = self
            .open
            .as_ref()
            .and_then(OpenProject::path)
            .and_then(Path::file_name)
        {
            return name.to_string_lossy().into_owned();
        }
        format!("{}.{}", self.file_stem(), dimo_io::project::EXTENSION)
    }

    /// Base of suggested file names: the project file name, else the drawing name, without
    /// the extension; `project` without either.
    pub fn file_stem(&self) -> String {
        let Some(open) = &self.open else {
            return "project".to_owned();
        };
        let name = open.path().and_then(Path::file_name).map_or_else(
            || open.drawing.name.clone(),
            |n| n.to_string_lossy().into_owned(),
        );
        Path::new(&name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "project".to_owned())
    }

    /// Fixes today's date of [`Self::issue_defaults`]; `None` restores the real one.
    /// For tests and scripted runs.
    pub fn set_fixed_local_date(&mut self, date: Option<&str>) {
        self.env.set_fixed_local_date(date);
    }

    fn owner(&mut self) -> LockOwner {
        LockOwner {
            user: self.env.user_name(),
            pid: std::process::id(),
            since: self.env.now(),
        }
    }

    pub(crate) fn ensure_can_replace(&self, discard: bool) -> Result<(), CommandError> {
        if self.has_unsaved_changes() && !discard {
            return Err(CommandError::UnsavedChanges);
        }
        Ok(())
    }

    /// Creates a new, unsaved project from the drawing file at `path` (FR-DOC-07) and
    /// replaces the open project. `discard` allows dropping unsaved changes of the open
    /// project. Reading, opening and importing the drawing is `dimo-io`'s job
    /// ([`dimo_io::project::create_from_drawing_file`]); the drawing opens in the tile service,
    /// which the open project keeps.
    pub fn create_from_drawing(
        &mut self,
        tiles: &Arc<TileService>,
        path: &Path,
        discard: bool,
    ) -> Result<ProjectLoaded, CommandError> {
        self.ensure_can_replace(discard)?;
        let options = self.new_project_options();
        let created = create_from_drawing_file(path, tiles.as_ref(), options, &mut self.env)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.show_created(tiles, created, &name, discard)
    }

    /// [`AppSession::create_from_drawing`] for a drawing that is already in memory, stored
    /// under `file_name`: the demo drawing shipped with the app (A.7).
    pub fn create_from_drawing_bytes(
        &mut self,
        tiles: &Arc<TileService>,
        bytes: Vec<u8>,
        file_name: &str,
        discard: bool,
    ) -> Result<ProjectLoaded, CommandError> {
        self.ensure_can_replace(discard)?;
        let options = self.new_project_options();
        let created =
            create_from_drawing(bytes, file_name, tiles.as_ref(), options, &mut self.env)?;
        self.show_created(tiles, created, file_name, discard)
    }

    /// How a new project starts: empty part data, the report info of the settings and the
    /// autosave folder.
    fn new_project_options(&mut self) -> NewProject {
        NewProject {
            info: ProjectInfo::default(),
            // M3 decision 15: part of the initial state, so no undo step and not modified.
            report_info: dimo_report::issue::initial_report_info(&self.issue_defaults()),
            autosave: self.autosave_target(),
        }
    }

    fn autosave_target(&mut self) -> Option<AutosaveTarget> {
        self.autosave_dir.clone().map(|dir| AutosaveTarget {
            dir,
            owner: self.owner(),
        })
    }

    fn show_created(
        &mut self,
        tiles: &Arc<TileService>,
        created: CreatedProject,
        name: &str,
        discard: bool,
    ) -> Result<ProjectLoaded, CommandError> {
        let open = OpenProject {
            drawing: DocumentInfo::of(created.source.as_ref(), name)?,
            source: created.source,
            tiles: Arc::clone(tiles),
            project: created.session,
            revision: 0,
            journal_error: created
                .autosave_error
                .map(|e| (AutosaveReason::of(&e), e.to_string())),
            reported: Autosave::Clean,
        };
        Ok(self.replace(open, discard, None))
    }

    /// Opens project content that has no file as an unsaved project and replaces the open
    /// project (the sample project, A.7): not modified, no undo history, autosaved like a new
    /// project, and "save" asks for a place.
    pub fn open_unsaved_file(
        &mut self,
        tiles: &Arc<TileService>,
        file: ProjectFile,
        discard: bool,
    ) -> Result<ProjectLoaded, CommandError> {
        self.ensure_can_replace(discard)?;
        let autosave = self.autosave_target();
        let (mut project, autosave_error) = open_unsaved(file, autosave, &mut self.env);
        let mut open = match Self::with_drawing(tiles, &project) {
            Ok(drawing) => drawing.into_open(project),
            Err(error) => {
                // No autosave file may stay behind: it would be restored at the next start.
                if let Err(e) = project.discard_journal() {
                    tracing::warn!("cannot delete the autosave file: {e}");
                }
                return Err(error);
            }
        };
        open.journal_error = autosave_error.map(|e| (AutosaveReason::of(&e), e.to_string()));
        Ok(self.replace(open, discard, None))
    }

    /// Opens the project file or folder at `path` and replaces the open project. Replays its
    /// journal after a crash. Opening the open project again reloads it from disk.
    pub fn open_file(
        &mut self,
        tiles: &Arc<TileService>,
        path: &Path,
        discard: bool,
    ) -> Result<ProjectLoaded, CommandError> {
        self.ensure_can_replace(discard)?;
        let reopening = self
            .open
            .as_ref()
            .and_then(OpenProject::path)
            .is_some_and(|open| same_file(open, path));
        if reopening {
            // Our own lock would refuse the second open.
            self.close(discard)?;
        }
        let owner = self.owner();
        let (project, report) = ProjectSession::open(path, &owner)?;
        let open = Self::with_drawing(tiles, &project)?.into_open(project);
        let notice = OpenNotice::from_report(&report, false);
        Ok(self.replace(open, discard, notice))
    }

    /// Restores the newest project that was never saved and is left in the autosave folder by
    /// a crash. Its notice is handed out by the next [`AppSession::state`]. Does nothing if a
    /// project is open.
    pub fn recover_unsaved(&mut self, tiles: &Arc<TileService>) -> Result<bool, CommandError> {
        let Some(dir) = self.autosave_dir.clone() else {
            return Ok(false);
        };
        if self.open.is_some() {
            return Ok(false);
        }
        let owner = self.owner();
        let Some(recovered) = autosave::recover_unsaved(&dir, &owner)? else {
            return Ok(false);
        };
        let open = Self::with_drawing(tiles, &recovered.session)?.into_open(recovered.session);
        let notice = OpenNotice::from_report(&recovered.report, true);
        let loaded = self.replace(open, false, notice);
        self.pending_notice = loaded.notice;
        Ok(true)
    }

    /// Opens the drawing of the current revision in the tile service, through the source its
    /// revision names ([`dimo_io::project::open_drawing`]).
    fn with_drawing(
        tiles: &Arc<TileService>,
        project: &ProjectSession,
    ) -> Result<OpenedDrawing, CommandError> {
        let opened = open_drawing(project, tiles.as_ref())?;
        let name = project
            .project()
            .current_revision()
            .map(|r| r.file_name.clone())
            .unwrap_or_default();
        Ok(OpenedDrawing {
            drawing: DocumentInfo::of(opened.source.as_ref(), &name)?,
            source: opened.source,
            tiles: Arc::clone(tiles),
        })
    }

    /// Puts `open` in place of the open project, which is closed: its journal is discarded if
    /// it had no unsaved changes or `discard` is set, else kept for recovery.
    fn replace(
        &mut self,
        open: OpenProject,
        discard: bool,
        notice: Option<OpenNotice>,
    ) -> ProjectLoaded {
        // The same drawing in the same tile service stays registered for the new project.
        let keep = (Arc::clone(&open.tiles), open.key());
        if let Some(old) = self.open.replace(open) {
            Self::release(old, discard, Some(&keep));
        }
        self.session += 1;
        ProjectLoaded {
            session: self.session,
            snapshot: self.open.as_mut().map(OpenProject::snapshot),
            notice,
        }
    }

    /// Closes the open project. Unsaved changes need `discard`; they are then lost.
    pub fn close(&mut self, discard: bool) -> Result<ProjectLoaded, CommandError> {
        self.ensure_can_replace(discard)?;
        if let Some(old) = self.open.take() {
            Self::release(old, discard, None);
        }
        self.session += 1;
        Ok(ProjectLoaded {
            session: self.session,
            snapshot: None,
            notice: None,
        })
    }

    /// Ends the app: releases the project. Unsaved changes stay in the journal and are
    /// recovered at the next open or start, since the user did not choose to discard them.
    pub fn shutdown(&mut self) {
        if let Some(mut old) = self.open.take() {
            old.flush();
            Self::release(old, false, None);
        }
    }

    fn release(mut old: OpenProject, discard: bool, keep: Option<&(Arc<TileService>, Sha256Hex)>) {
        if (discard || !old.project.is_modified())
            && let Err(error) = old.project.discard_journal()
        {
            tracing::warn!("cannot delete the journal of the closed project: {error}");
        }
        let kept =
            keep.is_some_and(|(tiles, hash)| Arc::ptr_eq(tiles, &old.tiles) && *hash == old.key());
        if !kept {
            old.tiles.close_document(&old.key());
        }
        // Dropping `old` drops its project session, which releases the lock.
    }

    /// Saves to the project file. Fails with [`CommandError::Project`] (`no_file`) if it has
    /// none: use [`AppSession::save_as`].
    pub fn save(&mut self) -> Result<ProjectStatusChanged, CommandError> {
        let open = self.open.as_mut().ok_or(CommandError::NoProject)?;
        open.project.save()?;
        open.journal_error = None;
        Ok(ProjectStatusChanged {
            session: self.session,
            status: open.status(),
        })
    }

    /// Saves to `path` as a ZIP file (or a project folder, if `path` is one), which becomes the
    /// project file. The project session locks the new file first.
    pub fn save_as(&mut self, path: &Path) -> Result<ProjectStatusChanged, CommandError> {
        if self
            .open
            .as_ref()
            .and_then(OpenProject::path)
            .is_some_and(|open| same_file(open, path))
        {
            return self.save();
        }
        let owner = self.owner();
        let open = self.open.as_mut().ok_or(CommandError::NoProject)?;
        open.project.save_as(path, Layout::of(path), &owner)?;
        open.journal_error = None;
        Ok(ProjectStatusChanged {
            session: self.session,
            status: open.status(),
        })
    }

    /// Executes a document command as one undo step and journals it (D-28). Image edits are
    /// refused here: their sheet geometry is derived in Rust by
    /// [`AppSession::apply_image_edit`], never taken from the frontend (R.20, rule 2).
    pub fn execute(&mut self, command: Command) -> Result<ProjectPatched, CommandError> {
        if has_image_edit(&command) {
            return Err(CommandError::Rejected {
                reason: dimo_core::RejectReason::InvalidImageEdit,
                message: "image edits are applied through apply_image_edit".to_owned(),
            });
        }
        self.execute_trusted(command)
    }

    fn execute_trusted(&mut self, command: Command) -> Result<ProjectPatched, CommandError> {
        let open = self.open.as_mut().ok_or(CommandError::NoProject)?;
        let patch = open.project.execute(command, &mut self.env)?;
        Ok(Self::patched(self.session, open, patch))
    }

    /// Plans new edit settings for one page of the image drawing (R.20): the command with
    /// its sheet map, and how many balloons it would move off the sheet.
    pub fn plan_image_edit(
        &self,
        page: u32,
        edit: &ImageEdit,
    ) -> Result<dimo_io::project::ImageEditPlan, CommandError> {
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        Ok(dimo_io::project::plan_image_edit(
            open.project.project(),
            open.source.as_ref(),
            page,
            edit,
        )?)
    }

    /// Applies new edit settings to one page of the image drawing as one undo step, with the
    /// sheet size and balloon positions derived in Rust (R.20). If balloons would leave the
    /// sheet and `move_off_sheet` is not set, nothing changes and their number comes back, so
    /// the user can be asked (R01 decision 10). The patch carries the new drawing.
    pub fn apply_image_edit(
        &mut self,
        page: u32,
        edit: &ImageEdit,
        move_off_sheet: bool,
    ) -> Result<ImageEditOutcome, CommandError> {
        let plan = self.plan_image_edit(page, edit)?;
        if plan.off_sheet > 0 && !move_off_sheet {
            return Ok(ImageEditOutcome::OffSheet {
                balloons: plan.off_sheet,
            });
        }
        let patched = self.execute_trusted(plan.command)?;
        Ok(ImageEditOutcome::Applied { patched })
    }

    /// The image drawing source of the open project, for the image editor (R.20).
    pub fn image_source(&self) -> Result<Arc<dyn RasterSource>, CommandError> {
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        if open.source.as_image().is_none() {
            return Err(CommandError::Rejected {
                reason: dimo_core::RejectReason::NotAnImage,
                message: "the drawing is not a photo or scan".to_owned(),
            });
        }
        Ok(Arc::clone(&open.source))
    }

    /// Render key of the open drawing, `None` without a project.
    pub fn drawing_key(&self) -> Option<Sha256Hex> {
        self.open.as_ref().map(OpenProject::key)
    }

    /// Undoes the last command (NFR-REL-02).
    pub fn undo(&mut self) -> Result<ProjectPatched, CommandError> {
        let open = self.open.as_mut().ok_or(CommandError::NoProject)?;
        let patch = open.project.undo(&mut self.env)?;
        Ok(Self::patched(self.session, open, patch))
    }

    /// Applies the last undone command again.
    pub fn redo(&mut self) -> Result<ProjectPatched, CommandError> {
        let open = self.open.as_mut().ok_or(CommandError::NoProject)?;
        let patch = open.project.redo(&mut self.env)?;
        Ok(Self::patched(self.session, open, patch))
    }

    fn patched(session: u32, open: &mut OpenProject, patch: Patch) -> ProjectPatched {
        let mut drawing = None;
        if !patch.is_empty() {
            open.revision += 1;
            // The project session journaled the change; this keeps a failure for the status.
            open.note_journal();
            // An image edit, or its undo or redo, changes how the drawing is drawn (R.20).
            drawing = open.sync_drawing_or_log();
        }
        ProjectPatched {
            session,
            revision: open.revision,
            patch,
            status: open.status(),
            drawing,
        }
    }

    /// The autosave timer (D-28): writes pending journal entries. Returns the new status if the
    /// autosave state changed since it was last sent.
    pub fn autosave_tick(&mut self) -> Option<ProjectStatusChanged> {
        let open = self.open.as_mut()?;
        open.flush();
        if open.autosave() == open.reported {
            return None;
        }
        Some(ProjectStatusChanged {
            session: self.session,
            status: open.status(),
        })
    }
}

/// True if `command` is or contains an image edit.
fn has_image_edit(command: &Command) -> bool {
    match command {
        Command::SetImageEdit { .. } => true,
        Command::Batch { commands } => commands.iter().any(has_image_edit),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimo_io::project::OpenReport;

    #[test]
    fn notice_only_when_there_is_something_to_tell() {
        assert_eq!(OpenNotice::from_report(&OpenReport::default(), false), None);
        let report = OpenReport {
            recovered_entries: 3,
            ..OpenReport::default()
        };
        let notice = OpenNotice::from_report(&report, false).unwrap();
        assert_eq!(notice.recovered_changes, 3);
        assert!(OpenNotice::from_report(&OpenReport::default(), true).is_some());
    }

    #[test]
    fn empty_session_has_no_project() {
        let mut session = AppSession::new(None);
        let state = session.state();
        assert_eq!(state.session, 0);
        assert!(state.snapshot.is_none());
        assert!(matches!(
            session.execute(Command::UnlockNumbering),
            Err(CommandError::NoProject)
        ));
        assert!(matches!(session.undo(), Err(CommandError::NoProject)));
        assert!(!session.has_unsaved_changes());
        assert_eq!(session.autosave_tick(), None);
        assert_eq!(session.suggested_file_name(), "project.dimo");
    }
}
