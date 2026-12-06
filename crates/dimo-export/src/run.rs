//! One export run against a project (MF D.4, D-23, T3.9, M3 decisions 15 and 17).
//!
//! An export has three phases, because rendering takes time and must not hold the project:
//!
//! 1. [`begin`], with the project session at hand: stores what the export stores before it
//!    reads (the numbering lock of an issued drawing or list export, or today's report date of
//!    a report export without one), then takes the [`Snapshot`] with the report info the file
//!    prints. A report exported as issued changes nothing yet and hands back a
//!    [`PendingIssue`].
//! 2. [`produce`], without the project: builds and renders the snapshot and hands the bytes
//!    to a [`Sink`], which reports the steps, may stop between them and writes the file.
//! 3. [`PendingIssue::record`], with the project session again: records the written file as
//!    issued, unless the project changed since the snapshot.
//!
//! The order is in the types: the hash [`PendingIssue::record`] needs exists only after
//! [`produce`] wrote the file. Callers that only read (the report preview, the command line
//! tool) take a [`Snapshot`] and call [`Snapshot::printed`], which prints the same report info
//! as a not issued export and stores nothing.
//!
//! The rules behind the plan live in [`dimo_report::issue`].

use dimo_core::{
    CommandError, Environment, Patch, Project, ReportInfo, Sha256Hex, TemplateRef, Timestamp,
};
use dimo_io::project::{ProjectFile, ProjectSession, sha256};
use dimo_pdf::PdfEngine;
use dimo_report::TemplateSet;
use dimo_report::issue::IssueDefaults;

use crate::plan::{plan, record_command};
use crate::{ExportError, ExportFormat, RenderOptions, Source, prepare_with};

/// The drawing file of the current revision is not in the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the drawing of the current revision is missing")]
pub struct MissingDrawing;

/// An immutable copy of what an export reads, so it renders without the project session.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The project as the export prints it.
    pub project: Project,
    /// Time of the last change of the project, for dates written into exports (FR-EXP-11).
    pub modified: Timestamp,
    /// The drawing file of the current revision, when the export needs it.
    pub drawing: Option<Vec<u8>>,
    /// The template set of the user that reports render with (FR-EXP-07); `None` is the
    /// bundled set. Held in the snapshot, so a job renders what was chosen even if the template
    /// folder changes meanwhile.
    pub template: Option<TemplateSet>,
}

impl Snapshot {
    /// The open project as it is now; with the drawing file if `with_drawing`.
    pub fn of_session(
        session: &ProjectSession,
        with_drawing: bool,
    ) -> Result<Self, MissingDrawing> {
        let drawing = if with_drawing {
            Some(session.current_drawing().ok_or(MissingDrawing)?.to_vec())
        } else {
            None
        };
        Ok(Self {
            project: session.project().clone(),
            modified: session.modified(),
            drawing,
            template: None,
        })
    }

    /// The snapshot with reports rendered by `template` (FR-EXP-07).
    #[must_use]
    pub fn with_template(mut self, template: Option<TemplateSet>) -> Self {
        self.template = template;
        self
    }

    /// A saved project file as it is on disk, without its journal (the command line tool);
    /// with the drawing file if `with_drawing`.
    pub fn of_file(file: &ProjectFile, with_drawing: bool) -> Result<Self, MissingDrawing> {
        let drawing = if with_drawing {
            let revision = file.project.current_revision().ok_or(MissingDrawing)?;
            Some(
                file.drawing(&revision.sha256)
                    .ok_or(MissingDrawing)?
                    .to_vec(),
            )
        } else {
            None
        };
        Ok(Self {
            project: file.project.clone(),
            modified: file.modified(),
            drawing,
            template: None,
        })
    }

    /// The snapshot as an export of `format` that is not issued prints it, storing nothing: a
    /// report without a report date prints today's date from `defaults`, as [`begin`] would
    /// store it first (T3.9). For the preview and for tools that only read.
    #[must_use]
    pub fn printed(mut self, format: ExportFormat, defaults: &IssueDefaults) -> Self {
        plan(&self.project, format, false, defaults).apply(&mut self.project);
        self
    }

    /// What [`crate::render`] reads.
    pub fn source(&self) -> Source<'_> {
        Source {
            project: &self.project,
            modified: &self.modified,
            drawing: self.drawing.as_deref(),
        }
    }
}

/// What [`begin`] stored in the project before the snapshot, as its own undo step. The patch
/// is empty if the project already was in that state.
#[derive(Debug, Clone, PartialEq)]
pub enum Stored {
    /// The numbering lock of a drawing or list exported as issued (D-23). It stays when the
    /// export fails afterwards.
    NumberingLock(Patch),
    /// Today's date as the report date of a project without one, so later exports print the
    /// same date (T3.9, FR-EXP-11).
    ReportDate(Patch),
}

/// A started export.
#[derive(Debug, Clone, PartialEq)]
pub struct Begun {
    /// What to render.
    pub snapshot: Snapshot,
    /// What was stored first, for the caller to tell its frontend.
    pub stored: Option<Stored>,
    /// For a report exported as issued: the record to make once the file is written.
    pub pending: Option<PendingIssue>,
}

/// Why an export could not start.
#[derive(Debug, thiserror::Error)]
pub enum BeginError {
    /// The step before the snapshot was refused.
    #[error(transparent)]
    Command(#[from] CommandError),
    /// The export needs the drawing file and the project does not hold it.
    #[error(transparent)]
    MissingDrawing(#[from] MissingDrawing),
    /// The export was asked as issued, but the project cannot record it as issued
    /// ([`ExportFormat::issuable`]).
    #[error("{0:?} cannot be exported as issued")]
    NotIssuable(ExportFormat),
}

/// Starts an export of the open project as `format`, issued or not: phase 1 of the module
/// docs. `defaults` are the company, inspector and today's date of the app.
pub fn begin(
    session: &mut ProjectSession,
    env: &mut dyn Environment,
    format: ExportFormat,
    issued: bool,
    defaults: &IssueDefaults,
) -> Result<Begun, BeginError> {
    // Checked before anything is stored: an export that cannot start stores nothing.
    if issued && !format.issuable() {
        return Err(BeginError::NotIssuable(format));
    }
    if format.needs_drawing() && session.current_drawing().is_none() {
        return Err(MissingDrawing.into());
    }
    let plan = plan(session.project(), format, issued, defaults);
    let stored = match plan.before.clone() {
        Some(command) => {
            let patch = session.execute(command, env)?;
            Some(if format.report().is_some() {
                Stored::ReportDate(patch)
            } else {
                Stored::NumberingLock(patch)
            })
        }
        None => None,
    };
    let mut snapshot = Snapshot::of_session(session, format.needs_drawing())?;
    plan.apply(&mut snapshot.project);
    let pending = match (plan.issued, plan.report_info) {
        (true, Some(printed)) => Some(PendingIssue {
            printed,
            format,
            stamp: session.change_stamp(),
            template: None,
        }),
        _ => None,
    };
    Ok(Begun {
        snapshot,
        stored,
        pending,
    })
}

/// A step of [`produce`], reported to the [`Sink`] before it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Building the report model.
    Building,
    /// Rendering the bytes.
    Rendering,
    /// Writing the file.
    Writing,
}

impl Step {
    /// How much of the export is done when the step starts, 0 to 1 (NFR-PERF-06).
    pub const fn fraction(self) -> f64 {
        match self {
            Self::Building => 0.0,
            Self::Rendering => 0.2,
            Self::Writing => 0.8,
        }
    }

    /// The name of the step in progress messages.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Building => "building",
            Self::Rendering => "rendering",
            Self::Writing => "writing",
        }
    }
}

/// The sink asked to stop the export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

/// Where an export goes: it hears about each step, may cancel between steps, and writes the
/// bytes. The desktop app's sink reports progress and writes a file atomically.
pub trait Sink {
    /// Why writing failed.
    type Error;

    /// `step` is about to start. `Err` stops the export; nothing was written then.
    fn step(&mut self, step: Step) -> Result<(), Cancelled>;

    /// Takes the finished file. Must write all of it or nothing.
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
}

/// Why [`produce`] wrote no file.
#[derive(Debug)]
pub enum ProduceError<E> {
    /// The sink cancelled between two steps.
    Cancelled,
    /// The export could not be built or rendered.
    Export(ExportError),
    /// The sink could not write.
    Write(E),
}

/// Builds, renders and writes `snapshot`: phase 2 of the module docs. Returns the SHA-256 of
/// the written bytes. `pdf` is needed for the ballooned PDF only. Same snapshot and options,
/// same bytes (FR-EXP-11).
pub fn produce<S: Sink>(
    snapshot: &Snapshot,
    options: RenderOptions,
    pdf: Option<&PdfEngine>,
    sink: &mut S,
) -> Result<Sha256Hex, ProduceError<S::Error>> {
    let source = snapshot.source();
    let mut step = |step| sink.step(step).map_err(|Cancelled| ProduceError::Cancelled);
    step(Step::Building)?;
    let prepared =
        prepare_with(&source, options, snapshot.template.as_ref()).map_err(ProduceError::Export)?;
    step(Step::Rendering)?;
    let bytes = prepared
        .render(&source, options, pdf)
        .map_err(ProduceError::Export)?;
    step(Step::Writing)?;
    sink.write(&bytes).map_err(ProduceError::Write)?;
    Ok(sha256(&bytes))
}

/// A report exported as issued that still has to be recorded (M3 decision 17).
#[derive(Debug, Clone, PartialEq)]
pub struct PendingIssue {
    printed: ReportInfo,
    format: ExportFormat,
    /// [`ProjectSession::change_stamp`] when the snapshot was taken.
    stamp: u64,
    /// The template of the user the file is rendered with; `None` is the bundled set.
    template: Option<TemplateRef>,
}

/// What became of a [`PendingIssue`].
#[derive(Debug, Clone, PartialEq)]
pub enum Recorded {
    /// Recorded as one undo step.
    Done(Patch),
    /// The project changed after the snapshot, so the file no longer shows it. Nothing was
    /// recorded.
    ProjectChanged,
}

/// Why an issued report could not be recorded.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    /// The bundled template reference does not load.
    #[error(transparent)]
    Export(#[from] ExportError),
    /// The record was refused.
    #[error(transparent)]
    Command(#[from] CommandError),
}

impl PendingIssue {
    /// The report info the file shows.
    pub fn printed(&self) -> &ReportInfo {
        &self.printed
    }

    /// The record names this template instead of the bundled one: the file is rendered with
    /// the snapshot's [`Snapshot::template`] (FR-EXP-07).
    #[must_use]
    pub fn with_template(mut self, template: &TemplateSet) -> Self {
        self.template = Some(crate::template_ref(template));
        self
    }

    /// Records the file with hash `output_sha256`, written by [`produce`], as issued: phase 3
    /// of the module docs. Locks the numbering if it is not locked yet, stores the printed
    /// report info and adds the [`dimo_core::IssuedReport`], all as one undo step. `session`
    /// must be the session [`begin`] ran on; if it changed since, nothing is recorded.
    pub fn record(
        &self,
        session: &mut ProjectSession,
        env: &mut dyn Environment,
        output_sha256: Sha256Hex,
    ) -> Result<Recorded, RecordError> {
        if session.change_stamp() != self.stamp {
            return Ok(Recorded::ProjectChanged);
        }
        let command = record_command(
            session.project(),
            &self.printed,
            self.format,
            self.template.clone(),
            output_sha256,
        )?;
        Ok(Recorded::Done(session.execute(command, env)?))
    }
}
