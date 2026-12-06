//! The project that is open in the app: its session from `dimo-io`, drawing, revision and
//! autosave state.

use std::path::Path;
use std::sync::Arc;

use dimo_core::Sha256Hex;
use dimo_io::project::{ProjectSession, open_revision};
use dimo_pdf::RasterSource;
use dimo_pdf::tiles::TileService;

use super::{Autosave, ProjectSnapshot, ProjectStatus};
use crate::ipc::{AutosaveReason, CommandError, DocumentInfo};

/// A project that is open in the app.
#[derive(Debug)]
pub(super) struct OpenProject {
    /// Holds the project lock; dropping it releases the project for other instances.
    pub(super) project: ProjectSession,
    pub(super) drawing: DocumentInfo,
    /// The drawing source, registered in `tiles` under its render key ([`OpenProject::key`]).
    pub(super) source: Arc<dyn RasterSource>,
    /// The tile service the drawing is registered in.
    pub(super) tiles: Arc<TileService>,
    pub(super) revision: u32,
    /// Error of the last journal write, cleared by the next successful one. A new project
    /// that could not get an autosave file starts with that error.
    pub(super) journal_error: Option<(AutosaveReason, String)>,
    /// Autosave state last sent to the frontend.
    pub(super) reported: Autosave,
}

/// The drawing of a project, opened in the tile service.
#[derive(Debug)]
pub(super) struct OpenedDrawing {
    pub(super) drawing: DocumentInfo,
    pub(super) source: Arc<dyn RasterSource>,
    pub(super) tiles: Arc<TileService>,
}

impl OpenedDrawing {
    /// The open project of `project` with this drawing.
    pub(super) fn into_open(self, project: ProjectSession) -> OpenProject {
        OpenProject {
            project,
            drawing: self.drawing,
            source: self.source,
            tiles: self.tiles,
            revision: 0,
            journal_error: None,
            reported: Autosave::Clean,
        }
    }
}

impl OpenProject {
    pub(super) fn autosave(&self) -> Autosave {
        if let Some((reason, message)) = &self.journal_error {
            return Autosave::Failed {
                reason: *reason,
                message: message.clone(),
            };
        }
        if !self.project.is_modified() {
            return Autosave::Clean;
        }
        if self.project.location().is_some() || self.project.autosave_path().is_some() {
            Autosave::Journaled
        } else {
            Autosave::Failed {
                reason: AutosaveReason::NoFolder,
                message: "no autosave folder available".to_owned(),
            }
        }
    }

    pub(super) fn status(&mut self) -> ProjectStatus {
        let autosave = self.autosave();
        self.reported = autosave.clone();
        let document = self.project.document();
        ProjectStatus {
            file_name: self
                .project
                .location()
                .and_then(|(path, _)| path.file_name())
                .map(|name| name.to_string_lossy().into_owned()),
            modified: self.project.is_modified(),
            can_undo: document.can_undo(),
            can_redo: document.can_redo(),
            autosave,
        }
    }

    pub(super) fn snapshot(&mut self) -> ProjectSnapshot {
        ProjectSnapshot {
            revision: self.revision,
            project: self.project.project().clone(),
            drawing: self.drawing.clone(),
            status: self.status(),
        }
    }

    /// Retries the journal write, for the autosave timer and before the app ends (D-28).
    pub(super) fn flush(&mut self) {
        self.project.autosave();
        self.note_journal();
    }

    /// Takes over the result of the project session's last journal write for the status.
    pub(super) fn note_journal(&mut self) {
        self.journal_error = self.project.journal_error().map(|error| {
            // The session target, as before the split, so log searches keep working.
            tracing::warn!(target: "dimo_desktop::session", "autosave journal write failed: {error}");
            (AutosaveReason::of(error), error.to_string())
        });
    }

    /// [`OpenProject::sync_drawing`] after a change that is already made: a failure is
    /// logged and the drawing stays as it was, so the patch still reaches the frontend.
    pub(super) fn sync_drawing_or_log(&mut self) -> Option<DocumentInfo> {
        self.sync_drawing().unwrap_or_else(|error| {
            tracing::warn!("cannot show the drawing as the project now names it: {error}");
            None
        })
    }

    /// Shows the drawing the project now says: the file of another current revision after a
    /// revision import, a switch of the current revision or their undo or redo (A.20), else the
    /// image with the edit settings the project now holds, after an image edit or its undo or
    /// redo (R.20). Registers the new source in the tile service, releases the old one and
    /// returns its description; `None` if nothing changed. Reuses the decoded pages of an image.
    fn sync_drawing(&mut self) -> Result<Option<DocumentInfo>, CommandError> {
        if let Some(info) = self.sync_revision()? {
            return Ok(Some(info));
        }
        let Some(image) = self.source.as_image() else {
            return Ok(None);
        };
        let Some(pages) = self
            .project
            .project()
            .current_revision()
            .and_then(|r| r.source.image_pages())
        else {
            return Ok(None);
        };
        if image.edits() == pages {
            return Ok(None);
        }
        let edited: Arc<dyn RasterSource> = Arc::new(image.with_edits(pages)?);
        let registered = self.tiles.insert_source(edited);
        let info = DocumentInfo::of(registered.as_ref(), &self.drawing.name)?;
        let old = self.key();
        self.source = registered;
        self.drawing = info.clone();
        if old != self.key() {
            self.tiles.close_document(&old);
        }
        Ok(Some(info))
    }

    /// Opens the file of the current revision if the open drawing is another file (A.20).
    fn sync_revision(&mut self) -> Result<Option<DocumentInfo>, CommandError> {
        let Some(current) = self.project.project().current_revision() else {
            return Ok(None);
        };
        if current.sha256 == *self.source.content_hash() {
            return Ok(None);
        }
        let (id, name) = (current.id, current.file_name.clone());
        let opened = open_revision(&self.project, id, self.tiles.as_ref())?;
        let info = DocumentInfo::of(opened.source.as_ref(), &name)?;
        let old = self.key();
        self.source = opened.source;
        self.drawing = info.clone();
        if old != self.key() {
            self.tiles.close_document(&old);
        }
        Ok(Some(info))
    }

    /// The key the drawing is registered under in the tile service and named by in tile URLs.
    pub(super) fn key(&self) -> Sha256Hex {
        self.source.render_key()
    }

    pub(super) fn path(&self) -> Option<&Path> {
        self.project.location().map(|(path, _)| path)
    }
}

/// True if both paths name the same existing file or folder.
pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}
