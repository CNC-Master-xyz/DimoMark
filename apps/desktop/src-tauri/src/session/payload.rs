//! The IPC payloads of the open project (events and their parts) and the copies that exports
//! and recognition read from it.

use dimo_core::{Patch, Project, ReportInfo, Sha256Hex};
use dimo_io::project::OpenReport;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

use crate::ipc::{AutosaveReason, DocumentInfo};

/// Autosave state of the open project (NFR-REL-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Autosave {
    /// No changes since the project was opened or saved.
    Clean,
    /// Unsaved changes, all written to the autosave journal.
    Journaled,
    /// Unsaved changes that are not in a journal: the last write failed, or there is no
    /// place for a journal. The timer retries.
    Failed {
        /// Why, for the frontend to translate.
        reason: AutosaveReason,
        /// Diagnostic text for the "Details" line and bug reports.
        message: String,
    },
}

/// File, undo and autosave state of the open project, for toolbar and title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ProjectStatus {
    /// File name of the project without the directory; `null` until it is saved.
    pub file_name: Option<String>,
    /// True if there are changes that are not in the project file.
    pub modified: bool,
    /// True if undo has a step.
    pub can_undo: bool,
    /// True if redo has a step.
    pub can_redo: bool,
    /// Autosave state.
    pub autosave: Autosave,
}

/// Everything the frontend shows of an open project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ProjectSnapshot {
    /// Number of patches applied since the project was loaded.
    pub revision: u32,
    /// The project state.
    pub project: Project,
    /// The drawing of the current revision, opened for tile rendering.
    pub drawing: DocumentInfo,
    /// File, undo and autosave state.
    pub status: ProjectStatus,
}

/// What opening a project found worth telling the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct OpenNotice {
    /// A project that was never saved was restored from the autosave folder after a crash.
    pub restored_unsaved: bool,
    /// Changes replayed from the autosave journal after a crash.
    pub recovered_changes: u32,
    /// The last change before the crash was written incompletely and dropped.
    pub dropped_incomplete_change: bool,
    /// A journal that did not fit the project was moved to this file and not applied.
    pub set_aside_journal: Option<String>,
    /// The file had this older schema version and was converted (NFR-REL-03).
    pub migrated_from: Option<u32>,
}

impl OpenNotice {
    /// The notice for an open report, `None` if there is nothing to tell.
    pub(super) fn from_report(report: &OpenReport, restored_unsaved: bool) -> Option<Self> {
        let notice = Self {
            restored_unsaved,
            recovered_changes: u32::try_from(report.recovered_entries).unwrap_or(u32::MAX),
            dropped_incomplete_change: report.dropped_incomplete_line,
            set_aside_journal: report
                .discarded_journal
                .as_ref()
                .map(|(_, path)| path.display().to_string()),
            migrated_from: report.migrated_from,
        };
        let empty = !notice.restored_unsaved
            && notice.recovered_changes == 0
            && !notice.dropped_incomplete_change
            && notice.set_aside_journal.is_none()
            && notice.migrated_from.is_none();
        (!empty).then_some(notice)
    }
}

/// The project was created, opened, restored or closed. Event `project-loaded`; also the result
/// of `project_state`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "snake_case")]
pub struct ProjectLoaded {
    /// Increases with every load or close; patches name the session they belong to.
    pub session: u32,
    /// The project, `null` when none is open.
    pub snapshot: Option<ProjectSnapshot>,
    /// Shown once to the user, for example after crash recovery.
    pub notice: Option<OpenNotice>,
}

/// A command, undo or redo changed the project. Event `project-patched`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "snake_case")]
pub struct ProjectPatched {
    /// Session the patch belongs to.
    pub session: u32,
    /// Revision after the patch: the previous revision plus one.
    pub revision: u32,
    /// What changed.
    pub patch: Patch,
    /// State after the patch.
    pub status: ProjectStatus,
    /// The drawing, if the patch changed how it is drawn (image edit settings, R.20): its
    /// render key and sheet sizes replace the old ones. `null` if it stays as it was.
    pub drawing: Option<DocumentInfo>,
}

/// Answer of `apply_image_edit` (R.20).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ImageEditOutcome {
    /// The edit is applied as one undo step.
    Applied {
        /// The patch, with the new drawing.
        patched: ProjectPatched,
    },
    /// Nothing changed: the edit would move balloons off the sheet. Ask the user, then apply
    /// again with `move_off_sheet` to put them on the sheet edge.
    OffSheet {
        /// How many balloons.
        balloons: u32,
    },
}

/// File or autosave state changed without a patch: after save, save as, or an autosave write
/// on the timer. Event `project-status-changed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "snake_case")]
pub struct ProjectStatusChanged {
    /// Session the status belongs to.
    pub session: u32,
    /// The new state.
    pub status: ProjectStatus,
}

/// The user asked to close the window while the project has unsaved changes. The frontend asks
/// what to do and answers with `confirm_close`. Event `close-requested`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
pub struct CloseRequested;

/// An immutable copy of what an export reads, so the job runs without the session
/// ([`dimo_export::Snapshot`]).
pub use dimo_export::Snapshot as ExportSnapshot;

/// What an export starts from ([`AppSession::begin_export`](super::AppSession::begin_export)).
#[derive(Debug)]
pub struct ExportStart {
    /// The copy the job renders.
    pub snapshot: ExportSnapshot,
    /// For a report exported as issued: the record to make after the write.
    pub issued: Option<IssuePending>,
    /// For an issued drawing or list export: the patch of the numbering lock, to emit.
    pub lock: Option<ProjectPatched>,
    /// For a normal report export of a project without a report date: the patch that stored
    /// today's date, to emit (T3.9).
    pub date: Option<ProjectPatched>,
}

/// A report exported as issued whose file is not written yet. It is recorded only if the
/// project is still in the state of the snapshot when the file is written (M3 decision 17).
#[derive(Debug, Clone, PartialEq)]
pub struct IssuePending {
    /// [`AppSession::session`](super::AppSession::session) the export started in: another
    /// project must never get the record.
    pub(super) session: u32,
    pub(super) pending: dimo_export::PendingIssue,
}

impl IssuePending {
    /// The report info the file shows.
    pub fn printed(&self) -> &ReportInfo {
        self.pending.printed()
    }

    /// The record names `template` instead of the bundled set (A.22).
    #[must_use]
    pub fn with_template(self, template: &dimo_report::TemplateSet) -> Self {
        Self {
            session: self.session,
            pending: self.pending.with_template(template),
        }
    }
}

/// What recognition reads from the open project for one sheet (T2.6).
#[derive(Debug, Clone, PartialEq)]
pub struct RecognitionTarget {
    /// Content hash of the drawing, its key in the tile service.
    pub drawing: Sha256Hex,
    /// Zero based page of the sheet in the drawing.
    pub page: usize,
    /// Unit of the sheet (D-20).
    pub unit: dimo_core::Unit,
    /// Project settings, for the tolerance engine.
    pub settings: dimo_core::ProjectSettings,
    /// Custom tolerance tables stored in the project as (id, file text) (M2 decision 4).
    pub custom_tables: Vec<(String, String)>,
    /// Critical markers of the project profile, empty without one (FR-SET-01, D-26).
    pub critical_markers: Vec<String>,
}
