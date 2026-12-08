//! The open project's side of a drawing revision import (A.20, FR-RVC-01 to FR-RVC-03): what a
//! comparison job reads before it runs, the check that the project did not change while it ran,
//! and the import as one undo step. The comparison itself is `dimo_detect::revision`; the
//! commands and the job are in `crate::revision`.

use std::sync::Arc;

use dimo_core::{Command, Project, RevisionId, Sha256Hex};
use dimo_io::project::open_revision;
use dimo_pdf::{Opened, RasterSource};

use super::{AppSession, ProjectPatched, RecognitionTarget};
use crate::env::DesktopEnvironment;
use crate::ipc::{CommandError, RejectReason};

/// Names the state of the open project: the session (another project or a reload changes it)
/// and the patch counter (every change, undo and redo changes it). A plan built for one stamp
/// is applied only to the same stamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeStamp {
    session: u32,
    revision: u32,
}

#[cfg(test)]
impl ChangeStamp {
    /// A stamp for tests of job work that runs without a session.
    pub(crate) const TEST: Self = Self {
        session: 0,
        revision: 0,
    };
}

/// What a revision comparison job reads from the open project before it runs.
#[derive(Debug)]
pub struct RevisionBasis {
    /// A copy of the project with its current revision.
    pub project: Project,
    /// The drawing of the current revision.
    pub source: Arc<dyn RasterSource>,
    /// Settings and custom tables for the tolerance engine that reads changed and new callouts.
    pub target: RecognitionTarget,
    /// IDs and the clock for the new revision.
    pub env: DesktopEnvironment,
    /// The state the plan is built for.
    pub stamp: ChangeStamp,
}

impl AppSession {
    /// The state of the open project, see [`ChangeStamp`].
    pub fn change_stamp(&self) -> Result<ChangeStamp, CommandError> {
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        Ok(ChangeStamp {
            session: self.session,
            revision: open.revision,
        })
    }

    /// What a revision comparison needs from the open project (A.20).
    pub fn revision_basis(&self) -> Result<RevisionBasis, CommandError> {
        let stamp = self.change_stamp()?;
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        let project = open.project.project().clone();
        let unit = project
            .current_revision()
            .and_then(|r| r.sheets.first())
            .map_or(dimo_core::Unit::Mm, |s| s.unit);
        Ok(RevisionBasis {
            target: RecognitionTarget {
                drawing: open.key(),
                page: 0,
                unit,
                settings: project.settings.clone(),
                custom_tables: open.project.custom_tables(),
                critical_markers: project
                    .profile
                    .as_ref()
                    .map(|p| p.classification.critical_markers.clone())
                    .unwrap_or_default(),
            },
            project,
            source: Arc::clone(&open.source),
            env: self.env.clone(),
            stamp,
        })
    }

    /// Imports a new drawing revision (FR-RVC-01, FR-RVC-03): keeps its file `bytes` with the
    /// project and executes `command` (from `dimo_detect::revision::import_command`) as one undo
    /// step. Refused with `invalid_revision` if the project changed since `stamp`, because the
    /// plan then no longer fits it. The patch carries the drawing of the new revision.
    ///
    /// The journal does not carry drawing files: save right after this.
    pub fn import_revision(
        &mut self,
        stamp: ChangeStamp,
        bytes: Vec<u8>,
        command: Command,
    ) -> Result<ProjectPatched, CommandError> {
        if self.change_stamp()? != stamp {
            return Err(CommandError::Rejected {
                reason: RejectReason::InvalidRevision,
                message: "the project changed since the comparison; compare again".to_owned(),
            });
        }
        let open = self.open.as_mut().ok_or(CommandError::NoProject)?;
        let hash = Sha256Hex::of(&bytes);
        let already_there = open.project.drawing(&hash).is_some();
        open.project.insert_drawing(bytes);
        let result = self.execute_trusted(command);
        // A refused import must not leave its file in the project (it would stay in memory
        // until the project is closed; a file of an existing revision stays).
        if result.is_err()
            && !already_there
            && let Some(open) = self.open.as_mut()
        {
            open.project.remove_drawing(&hash);
        }
        result
    }

    /// The drawing of revision `id` of the open project, opened in the tile service of the
    /// project: the open drawing for the current revision. `newly_opened` says whether the
    /// caller must close it again.
    pub fn revision_source(&self, id: RevisionId) -> Result<Opened, CommandError> {
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        if open.project.project().current_revision == id {
            return Ok(Opened {
                source: Arc::clone(&open.source),
                newly_opened: false,
            });
        }
        Ok(open_revision(&open.project, id, open.tiles.as_ref())?)
    }
}
