//! What the shell reads from the open project, and the record of an issued report.

use std::path::{Path, PathBuf};

use dimo_core::{Project, Sha256Hex};
use dimo_export::{ExportFormat, Recorded, Stored};
use dimo_io::project::ProjectSession;

use super::{
    AppSession, ExportSnapshot, ExportStart, IssuePending, ProjectPatched, RecognitionTarget,
};
use crate::ipc::{CommandError, RejectReason};

impl AppSession {
    /// What an export job needs: a copy of the project, its last change time and, if
    /// `with_drawing`, the drawing file of the current revision.
    pub fn export_snapshot(&self, with_drawing: bool) -> Result<ExportSnapshot, CommandError> {
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        Ok(ExportSnapshot::of_session(&open.project, with_drawing)?)
    }

    /// Starts an export as `format`, issued or not ([`dimo_export::begin`]): stores what the
    /// export stores first (the numbering lock of an issued drawing or list export, T1.9, or
    /// today's report date of a report export without one, T3.9) and takes the snapshot with
    /// the report info the file prints. A report exported as issued changes nothing here; it
    /// is recorded after the write (M3 decisions 15 and 17).
    pub fn begin_export(
        &mut self,
        format: ExportFormat,
        issued: bool,
    ) -> Result<ExportStart, CommandError> {
        let defaults = self.issue_defaults();
        let session = self.session;
        let open = self.open.as_mut().ok_or(CommandError::NoProject)?;
        let begun =
            dimo_export::begin(&mut open.project, &mut self.env, format, issued, &defaults)?;
        let (mut lock, mut date) = (None, None);
        match begun.stored {
            Some(Stored::NumberingLock(patch)) => {
                lock = Some(Self::patched(session, open, patch));
            }
            Some(Stored::ReportDate(patch)) => date = Some(Self::patched(session, open, patch)),
            None => {}
        }
        Ok(ExportStart {
            snapshot: begun.snapshot,
            issued: begun
                .pending
                .map(|pending| IssuePending { session, pending }),
            lock,
            date,
        })
    }

    /// Records the report of `pending` as issued, now that its file with hash `output_sha256`
    /// is written (D-23, M3 decision 17, [`dimo_export::PendingIssue::record`]): the lock, the
    /// printed report info and the [`dimo_core::IssuedReport`] as one undo step. Returns
    /// `None` and changes nothing if the project changed since the snapshot or another
    /// project is open, because the file then does not show it.
    pub fn record_issued_report(
        &mut self,
        pending: &IssuePending,
        output_sha256: Sha256Hex,
    ) -> Result<Option<ProjectPatched>, CommandError> {
        let session = self.session;
        let open = self.open.as_mut().ok_or(CommandError::NoProject)?;
        if session != pending.session {
            return Ok(None);
        }
        let recorded = pending
            .pending
            .record(&mut open.project, &mut self.env, output_sha256)?;
        Ok(match recorded {
            Recorded::Done(patch) => Some(Self::patched(session, open, patch)),
            Recorded::ProjectChanged => None,
        })
    }

    /// The journal file of the open project, if one is open.
    pub fn journal_path(&self) -> Option<PathBuf> {
        self.open
            .as_ref()
            .and_then(|o| o.project.journal_path().map(Path::to_path_buf))
    }

    /// The open project, for tests and dev tools.
    pub fn project(&self) -> Option<&Project> {
        self.open.as_ref().map(|o| o.project.project())
    }

    /// What recognition needs for `sheet` of the current drawing revision (T2.6): the drawing
    /// in the tile service, the page, the unit and the project settings. Reads only.
    pub fn recognition_target(
        &self,
        sheet: dimo_core::SheetId,
    ) -> Result<RecognitionTarget, CommandError> {
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        let project = open.project.project();
        let found = project
            .current_revision()
            .and_then(|r| r.sheets.iter().find(|s| s.id == sheet))
            .ok_or_else(|| CommandError::Rejected {
                reason: RejectReason::UnknownSheet,
                message: format!("sheet {sheet} is not a sheet of the current drawing"),
            })?;
        Ok(RecognitionTarget {
            drawing: open.key(),
            page: usize::try_from(found.index).unwrap_or(usize::MAX),
            unit: found.unit,
            settings: project.settings.clone(),
            custom_tables: Self::custom_tables_of(&open.project),
        })
    }

    /// The custom tolerance tables the settings of `project` list, as (id, file text).
    fn custom_tables_of(project: &ProjectSession) -> Vec<(String, String)> {
        project
            .project()
            .settings
            .tolerance
            .custom_tables
            .iter()
            .filter_map(|t| {
                let bytes = project.table(&t.sha256)?;
                Some((
                    t.table.id.clone(),
                    String::from_utf8_lossy(bytes).into_owned(),
                ))
            })
            .collect()
    }

    /// The custom tolerance tables of the open project as (id, file text) (T2.8).
    pub fn custom_tables(&self) -> Result<Vec<(String, String)>, CommandError> {
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        Ok(Self::custom_tables_of(&open.project))
    }

    /// Change history of one characteristic, oldest first (FR-CHR-10).
    pub fn characteristic_history(
        &self,
        id: dimo_core::CharId,
    ) -> Result<Vec<dimo_core::HistoryEntry>, CommandError> {
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        Ok(open.project.characteristic_history(id))
    }

    /// Characteristics of the open project whose limits or result type changed after the last
    /// issued report (M3 decision 16).
    pub fn changed_since_issued_report(&self) -> Result<Vec<dimo_core::CharId>, CommandError> {
        let open = self.open.as_ref().ok_or(CommandError::NoProject)?;
        Ok(open.project.changed_since_issued_report())
    }

    /// Keeps a custom tolerance table file in the open project (M2 decision 4) and returns its
    /// hash. Validate it first; it is journaled with the first command whose settings list it.
    pub fn insert_table(&mut self, bytes: Vec<u8>) -> Result<Sha256Hex, CommandError> {
        let open = self.open.as_mut().ok_or(CommandError::NoProject)?;
        Ok(open.project.insert_table(bytes))
    }
}
