//! An open project: the document, its file, and the autosave journal (NFR-REL-01, D-28).
//!
//! The desktop shell keeps one [`ProjectSession`] per window and
//!
//! 1. changes the project with [`ProjectSession::execute`], [`ProjectSession::undo`] and
//!    [`ProjectSession::redo`], which write the journal themselves,
//! 2. calls [`ProjectSession::autosave`] every
//!    [`AUTOSAVE_INTERVAL`](crate::journal::AUTOSAVE_INTERVAL) to retry a failed journal write,
//! 3. calls [`ProjectSession::save`] or [`ProjectSession::save_as`] on request, which writes the
//!    project file and deletes the journal (compaction),
//! 4. calls [`ProjectSession::discard_journal`] when the user closes without saving.
//!
//! If the process dies in between, the journal survives and [`ProjectSession::open`] replays it.
//!
//! The session holds the lock that keeps other instances away from its file
//! ([`crate::lock`]): [`ProjectSession::open`] and [`ProjectSession::save_as`] take it, a new
//! project holds the lock of its autosave base file. Dropping the session releases it.
//!
//! A project that was never saved has no file to continue. Created with an autosave base file
//! ([`CreateOptions::autosave_base`]), its initial state is written to an autosave base file
//! (in the app data folder, see [`crate::autosave`]) and the journal continues that file.
//! [`ProjectSession::open_autosaved`] restores it after a crash as an unsaved project. Saving
//! or discarding deletes the base file together with its journal.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use dimo_core::{
    AuditEntry, Change, CharId, Command, CommandError, Document, Environment, HistoryEntry, Patch,
    Project, ProjectInfo, ReportInfo, Sha256Hex, Timestamp,
};

use super::error::ProjectError;
use super::import::ImportedDrawing;
use super::{Layout, ProjectFile};
use crate::journal::{self, Journal, Recovery};
use crate::lock::{LockOwner, ProjectLock};

/// How [`ProjectSession::create`] starts a project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateOptions {
    /// Part and order data.
    pub info: ProjectInfo,
    /// Report info the project starts with (M3 decision 15).
    pub report_info: ReportInfo,
    /// Autosave base file in the autosave folder ([`crate::autosave::base_path`]); `None`
    /// journals nothing until the first save.
    pub autosave_base: Option<PathBuf>,
}

/// What happened while opening a project.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpenReport {
    /// Schema version of the file if it was older and migrated (NFR-REL-03).
    pub migrated_from: Option<u32>,
    /// Number of journal entries replayed after a crash (NFR-REL-01).
    pub recovered_entries: usize,
    /// True if the last journal line was incomplete and dropped.
    pub dropped_incomplete_line: bool,
    /// A journal that did not fit the project: why, and where it was moved.
    pub discarded_journal: Option<(String, PathBuf)>,
}

/// An open project with undo history, audit log and autosave journal.
#[derive(Debug)]
pub struct ProjectSession {
    document: Document,
    /// Created time, audit log and drawings. `file.project` is the last saved state.
    file: ProjectFile,
    location: Option<(PathBuf, Layout)>,
    /// Base file of the journal while the project has no location (never saved).
    autosave: Option<PathBuf>,
    journal: Option<Journal>,
    /// Custom table files already written to the open journal (M2 decision 4, T2.8).
    journaled_tables: BTreeSet<Sha256Hex>,
    /// The project differs from the file because the journal was replayed.
    recovered: bool,
    /// Lock on the project file or the autosave base file, held for its `Drop`.
    lock: Option<ProjectLock>,
    /// Error of the last journal write, cleared by the next successful one and by a save.
    journal_error: Option<ProjectError>,
    /// Number of changes since the session started, see [`ProjectSession::change_stamp`].
    changes: u64,
}

impl ProjectSession {
    /// A new, unsaved project for one imported drawing. The project counts as created at the
    /// drawing's import time; its report info is part of the initial state (no command, no
    /// undo step, not modified, M3 decision 15). With an autosave base file, the initial
    /// state is written there now and the changes are journaled against it (NFR-REL-01).
    /// Fails only when the base file cannot be written.
    pub fn create(drawing: ImportedDrawing, options: CreateOptions) -> Result<Self, ProjectError> {
        let CreateOptions {
            info,
            report_info,
            autosave_base,
        } = options;
        let created = drawing.revision.imported_at.clone();
        let mut project = Project::new(info, drawing.revision);
        project.report_info = report_info;
        let mut file = ProjectFile::new(project, created);
        file.insert_drawing(drawing.bytes);
        let mut session = Self::from_file(file, None);
        if let Some(base) = autosave_base {
            session.start_autosave(base)?;
        }
        Ok(session)
    }

    /// Writes the saved state to the autosave base file `base` and journals against it from
    /// now on (NFR-REL-01). For a project without a location.
    pub(crate) fn start_autosave(&mut self, base: PathBuf) -> Result<(), ProjectError> {
        self.file.save(&base, Layout::Zip)?;
        self.autosave = Some(base);
        Ok(())
    }

    /// Everything a save would write now: the project as it is, the audit log with the entries
    /// not journaled yet, drawings and tables. Nothing is written and the session stays as it
    /// is. For project content that is built in memory (the sample project, A.7).
    pub fn to_file(&self) -> ProjectFile {
        let mut file = self.file.clone();
        file.project = self.document.project().clone();
        file.audit.extend_from_slice(self.document.audit());
        file
    }

    /// Restores an unsaved project from its autosave base file and journal. The project has no
    /// location: it needs "save as" like any new project. Locks the base file for `owner`
    /// first ([`ProjectError::InUse`] if another instance holds it).
    pub fn open_autosaved(
        base: &Path,
        owner: &LockOwner,
    ) -> Result<(Self, OpenReport), ProjectError> {
        let lock = ProjectLock::acquire(base, owner)?;
        let (mut session, report) = Self::load_autosaved(base)?;
        session.lock = Some(lock);
        Ok((session, report))
    }

    /// [`ProjectSession::open_autosaved`] without the lock: the caller holds it and hands it
    /// over with [`ProjectSession::hold`].
    pub(crate) fn load_autosaved(base: &Path) -> Result<(Self, OpenReport), ProjectError> {
        let (mut session, report) = Self::load(base)?;
        session.location = None;
        session.autosave = Some(base.to_owned());
        Ok((session, report))
    }

    /// Hands the session the lock of its autosave base file, taken by the caller.
    pub(crate) fn hold(&mut self, lock: ProjectLock) {
        self.lock = Some(lock);
    }

    /// Wraps project content that has no file yet (or whose file is managed elsewhere).
    pub fn from_file(file: ProjectFile, location: Option<(PathBuf, Layout)>) -> Self {
        Self {
            document: Document::new(file.project.clone()),
            file,
            location,
            autosave: None,
            journal: None,
            journaled_tables: BTreeSet::new(),
            recovered: false,
            lock: None,
            journal_error: None,
            changes: 0,
        }
    }

    /// Opens a project file or folder and replays its journal if the last session crashed.
    /// Locks it for `owner` first: fails with [`ProjectError::InUse`] if another instance (or
    /// another session of this one) has it open. Tools that only read use
    /// [`ProjectFile::load`], which takes no lock and leaves the journal alone.
    pub fn open(path: &Path, owner: &LockOwner) -> Result<(Self, OpenReport), ProjectError> {
        let lock = ProjectLock::acquire(path, owner)?;
        let (mut session, report) = Self::load(path)?;
        session.lock = Some(lock);
        Ok((session, report))
    }

    fn load(path: &Path) -> Result<(Self, OpenReport), ProjectError> {
        let loaded = ProjectFile::load(path)?;
        let mut report = OpenReport {
            migrated_from: loaded.migrated_from(),
            ..OpenReport::default()
        };
        let mut file = loaded.file;
        let mut current = file.project.clone();
        let mut journal = None;
        let mut journaled_tables = BTreeSet::new();
        match journal::recover(&journal::journal_path(path), &mut current)? {
            Recovery::Nothing => {}
            Recovery::Replayed {
                entries,
                tables,
                dropped_incomplete_line,
                journal: open,
            } => {
                report.recovered_entries = entries.len();
                report.dropped_incomplete_line = dropped_incomplete_line;
                file.audit.extend(entries);
                for (_, bytes) in tables {
                    journaled_tables.insert(file.insert_table(bytes));
                }
                journal = Some(open);
            }
            Recovery::Discarded { reason, moved_to } => {
                report.discarded_journal = Some((reason, moved_to));
            }
        }
        let recovered = journal.is_some();
        let session = Self {
            document: Document::new(current),
            file,
            location: Some((path.to_owned(), Layout::of(path))),
            autosave: None,
            journal,
            journaled_tables,
            recovered,
            lock: None,
            journal_error: None,
            changes: 0,
        };
        Ok((session, report))
    }

    /// The document: project state and undo history.
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Executes `command` as one undo step and journals it (D-28). Refuses a command that
    /// would list a custom table whose file is not stored in the project
    /// ([`CommandError::MissingTable`], M2 decision 4), since the project could then not be
    /// saved. A failed journal write does not undo the change: see
    /// [`ProjectSession::journal_error`].
    pub fn execute(
        &mut self,
        command: Command,
        env: &mut dyn Environment,
    ) -> Result<Patch, CommandError> {
        if let Some(id) = self.missing_table(&command) {
            return Err(CommandError::MissingTable(id));
        }
        if let Some(hash) = self.missing_drawing(&command) {
            return Err(CommandError::MissingDrawing(hash));
        }
        let patch = self.document.execute(command, env)?;
        Ok(self.changed(patch))
    }

    /// Undoes the last command and journals that (NFR-REL-02, D-28).
    pub fn undo(&mut self, env: &mut dyn Environment) -> Result<Patch, CommandError> {
        let patch = self.document.undo(env)?;
        Ok(self.changed(patch))
    }

    /// Applies the last undone command again and journals that (D-28).
    pub fn redo(&mut self, env: &mut dyn Environment) -> Result<Patch, CommandError> {
        let patch = self.document.redo(env)?;
        Ok(self.changed(patch))
    }

    /// What every change of the document passes: counts it and writes the journal.
    fn changed(&mut self, patch: Patch) -> Patch {
        if !patch.is_empty() {
            self.changes += 1;
            self.autosave();
        }
        patch
    }

    /// A number that differs after every change of the project (execute, undo, redo) within
    /// this session. Work that runs beside the session compares it to find out whether the
    /// project it started from is still the current one.
    pub fn change_stamp(&self) -> u64 {
        self.changes
    }

    /// Writes pending audit entries to the journal and remembers a failure for
    /// [`ProjectSession::journal_error`]. Runs after every change; the shell also calls it on
    /// a timer, which retries a failed write.
    pub fn autosave(&mut self) {
        self.journal_error = self.flush_journal().err();
    }

    /// Why the last journal write failed, `None` if it worked. The changes are then only in
    /// memory until a later write or a save succeeds.
    pub fn journal_error(&self) -> Option<&ProjectError> {
        self.journal_error.as_ref()
    }

    /// The current project state.
    pub fn project(&self) -> &Project {
        self.document.project()
    }

    /// The drawing file with this hash, for opening it in the PDF engine.
    pub fn drawing(&self, hash: &Sha256Hex) -> Option<&[u8]> {
        self.file.drawing(hash)
    }

    /// The saved audit log plus everything flushed since.
    pub fn audit(&self) -> &[dimo_core::AuditEntry] {
        &self.file.audit
    }

    /// Change history of one characteristic from the whole audit log, flushed or not
    /// (FR-CHR-10).
    pub fn characteristic_history(&self, id: CharId) -> Vec<HistoryEntry> {
        let mut history = dimo_core::characteristic_history(&self.file.audit, id);
        history.extend(dimo_core::characteristic_history(self.document.audit(), id));
        history
    }

    /// Characteristics whose limits or result type changed after the last issued report, from
    /// the whole audit log, flushed or not (M3 decision 16).
    pub fn changed_since_issued_report(&self) -> Vec<CharId> {
        dimo_core::changed_since_issued_report(
            self.document.project(),
            self.file.audit.iter().chain(self.document.audit()),
        )
    }

    /// Keeps a custom tolerance table file for the project and returns its hash. It is saved
    /// once the tolerance settings list it (M2 decision 4); validate it with `dimo-tolerance`
    /// first. Until the next save, the journal holds it with the first entry whose settings list
    /// it, so crash recovery never restores settings without their table (T2.8).
    pub fn insert_table(&mut self, bytes: Vec<u8>) -> Sha256Hex {
        self.file.insert_table(bytes)
    }

    /// The custom tolerance table file with this hash.
    pub fn table(&self, hash: &Sha256Hex) -> Option<&[u8]> {
        self.file.table(hash)
    }

    /// The custom tolerance tables the settings list, as `(id, file text)`, for building the
    /// tolerance context of the project. A listed table without its file is left out, so the
    /// context then reports it as missing.
    pub fn custom_tables(&self) -> Vec<(String, String)> {
        self.project()
            .settings
            .tolerance
            .custom_tables
            .iter()
            .filter_map(|t| {
                let bytes = self.table(&t.sha256)?;
                Some((
                    t.table.id.clone(),
                    String::from_utf8_lossy(bytes).into_owned(),
                ))
            })
            .collect()
    }

    /// The id of a custom table that `command` would list in the tolerance settings without
    /// its file in the project, `None` if all are present. Such a command must be refused,
    /// otherwise the project could not be saved (M2 decision 4).
    pub fn missing_table(&self, command: &Command) -> Option<String> {
        match command {
            Command::SetToleranceSettings { settings } => settings
                .custom_tables
                .iter()
                .find(|t| self.file.table(&t.sha256).is_none())
                .map(|t| t.table.id.clone()),
            Command::Batch { commands } => commands.iter().find_map(|c| self.missing_table(c)),
            _ => None,
        }
    }

    /// Keeps the drawing file of a new revision for the project and returns its hash
    /// (FR-RVC-01). Call it before executing
    /// [`Command::AddRevision`](dimo_core::Command::AddRevision), which is refused without the
    /// file. The file is saved once a revision uses it.
    ///
    /// The autosave journal does not carry drawing files. If the app dies after a revision
    /// was added and before the project was saved, the journal is set aside at the next open
    /// ([`OpenReport::discarded_journal`]) and the project opens as last saved. Save right
    /// after importing a revision.
    pub fn insert_drawing(&mut self, bytes: Vec<u8>) -> Sha256Hex {
        self.file.insert_drawing(bytes)
    }

    /// Drops a drawing file added with [`insert_drawing`](Self::insert_drawing) when the command
    /// that was to use it was refused. Only for a file that no revision uses.
    pub fn remove_drawing(&mut self, hash: &Sha256Hex) {
        self.file.remove_drawing(hash);
    }

    /// The hash of a drawing that `command` would add as a revision without its file in the
    /// project, `None` if all are present. Such a command must be refused, otherwise the
    /// project could not be saved.
    pub fn missing_drawing(&self, command: &Command) -> Option<Sha256Hex> {
        match command {
            Command::AddRevision { revision, .. } => self
                .file
                .drawing(&revision.sha256)
                .is_none()
                .then_some(revision.sha256),
            Command::Batch { commands } => commands.iter().find_map(|c| self.missing_drawing(c)),
            _ => None,
        }
    }

    /// The drawing file of the current revision, for exports.
    pub fn current_drawing(&self) -> Option<&[u8]> {
        let revision = self.project().current_revision()?;
        self.drawing(&revision.sha256)
    }

    /// When the project was last changed: the time of the newest audit entry, flushed or not,
    /// else the creation time. The manifest's `modified` of the next save. Exports take dates
    /// from here, never from the clock (FR-EXP-11).
    pub fn modified(&self) -> Timestamp {
        self.document
            .audit()
            .last()
            .map_or_else(|| self.file.modified(), |e| e.timestamp.clone())
    }

    /// The project file and its layout, `None` before the first save.
    pub fn location(&self) -> Option<(&Path, Layout)> {
        self.location
            .as_ref()
            .map(|(path, layout)| (path.as_path(), *layout))
    }

    /// The autosave base file of a project that was never saved.
    pub fn autosave_path(&self) -> Option<&Path> {
        self.autosave.as_deref()
    }

    /// The journal file, if one is open.
    pub fn journal_path(&self) -> Option<&Path> {
        self.journal.as_ref().map(Journal::path)
    }

    /// True if there are changes that are not in the project file.
    pub fn is_modified(&self) -> bool {
        self.recovered || self.document.is_modified()
    }

    /// Moves new audit entries of the document into the audit log and appends them to the
    /// journal (D-28). Returns the number of entries written.
    ///
    /// The journal is created on the first entry after a save, so a project without changes
    /// leaves no file. A project without a file journals against its autosave base file;
    /// without one either, its entries only go to the audit log. On a write error the entries
    /// stay pending and the next call retries. [`ProjectSession::autosave`] is this plus
    /// remembering the error.
    pub fn flush_journal(&mut self) -> Result<usize, ProjectError> {
        let pending = self.document.audit().len();
        if pending == 0 {
            return Ok(0);
        }
        let base = self
            .location
            .as_ref()
            .map(|(path, _)| path.as_path())
            .or(self.autosave.as_deref());
        if let Some(path) = base {
            if self.journal.is_none() {
                self.journal = Some(Journal::create(
                    &journal::journal_path(path),
                    &self.file.project,
                )?);
                self.journaled_tables.clear();
            }
            let tables =
                tables_to_journal(&self.file, &self.journaled_tables, self.document.audit());
            if let Some(journal) = &mut self.journal {
                journal.append_with_tables(&tables, self.document.audit())?;
            }
            let written: Vec<Sha256Hex> = tables.iter().map(|(hash, _)| *(*hash)).collect();
            self.journaled_tables.extend(written);
        }
        self.file.audit.extend(self.document.take_audit());
        Ok(pending)
    }

    /// Saves to the current file, then deletes the journal (compaction).
    pub fn save(&mut self) -> Result<(), ProjectError> {
        let (path, layout) = self.location.clone().ok_or(ProjectError::NoPath)?;
        self.write(&path, layout)
    }

    /// Saves to a new file, which becomes the current file. The journal of the old file is
    /// deleted after the save, since its changes are now in the new file. Locks the new file
    /// for `owner` first and releases the lock of the old one after the save.
    pub fn save_as(
        &mut self,
        path: &Path,
        layout: Layout,
        owner: &LockOwner,
    ) -> Result<(), ProjectError> {
        let same = self
            .location
            .as_ref()
            .is_some_and(|(open, _)| same_file(open, path));
        let lock = if same && self.lock.is_some() {
            None
        } else {
            Some(ProjectLock::acquire(path, owner)?)
        };
        self.write(path, layout)?;
        self.location = Some((path.to_owned(), layout));
        if let Some(lock) = lock {
            self.lock = Some(lock);
        }
        Ok(())
    }

    fn write(&mut self, path: &Path, layout: Layout) -> Result<(), ProjectError> {
        // The save is what makes the changes safe, so a failing journal must not stop it.
        // Entries the journal could not take stay pending in the document.
        let _ = self.flush_journal();
        let saved_len = self.file.audit.len();
        self.file.audit.extend_from_slice(self.document.audit());
        let saved_project =
            std::mem::replace(&mut self.file.project, self.document.project().clone());
        if let Err(error) = self.file.save(path, layout) {
            self.file.project = saved_project;
            self.file.audit.truncate(saved_len);
            return Err(error);
        }
        self.document.take_audit();
        self.document.mark_saved();
        self.recovered = false;
        self.journal_error = None;
        // The file is saved, so cleanup must not report a failed save. A journal left behind
        // no longer matches the saved state and is set aside as stale at the next open.
        let _ = self.discard_journal();
        Ok(())
    }

    /// Deletes the journal, for closing without saving. The unsaved changes are then lost.
    /// A project that was never saved also loses its autosave base file.
    pub fn discard_journal(&mut self) -> Result<(), ProjectError> {
        if let Some(journal) = self.journal.take() {
            self.journaled_tables.clear();
            journal.remove()?;
        }
        if let Some(base) = self.autosave.take() {
            // A journal from a crash that was not replayed may still lie next to the base.
            journal::remove_file(&journal::journal_path(&base))?;
            if let Err(error) = journal::remove_file(&base) {
                self.autosave = Some(base);
                return Err(error);
            }
        }
        Ok(())
    }
}

/// True if both paths name the same existing file or folder, however they are spelled.
fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Custom table files that `entries` list in the tolerance settings and that neither the saved
/// project file (the journal's base) nor the journal holds yet (T2.8, M2 decision 4).
fn tables_to_journal<'a>(
    file: &'a ProjectFile,
    journaled: &BTreeSet<Sha256Hex>,
    entries: &[AuditEntry],
) -> Vec<(&'a Sha256Hex, &'a [u8])> {
    let saved = &file.project.settings.tolerance.custom_tables;
    let mut out: Vec<(&Sha256Hex, &[u8])> = Vec::new();
    let listed = entries
        .iter()
        .flat_map(|e| &e.changes)
        .filter_map(|change| match change {
            Change::SettingsChanged { after, .. } => Some(&after.tolerance.custom_tables),
            _ => None,
        })
        .flatten();
    for table in listed {
        let needed = !journaled.contains(&table.sha256)
            && !saved.iter().any(|t| t.sha256 == table.sha256)
            && !out.iter().any(|(hash, _)| **hash == table.sha256);
        if needed && let Some((hash, bytes)) = file.tables.get_key_value(&table.sha256) {
            out.push((hash, bytes.as_slice()));
        }
    }
    out
}
