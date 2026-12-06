//! Several exports of one saved project in one run: `dimo export` with `--ballooned-pdf`,
//! `--csv`, `--xlsx` and `--json`, and `dimo report` (FR-AUT-01, FR-AUT-02).
//!
//! Every file is the bytes of [`crate::export::export_file`], the same code the desktop app
//! renders with, so the same project and options give byte identical files (FR-EXP-11). The
//! project is read once. An output that fails does not stop the others; the exit code is 1 then.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use dimo_core::Language;
use dimo_export::{BalloonMode, ExportFormat, RenderOptions};
use dimo_io::project::{ProjectFile, sha256};
use dimo_pdf::PdfEngine;
use dimo_report::TemplateSet;
use serde::Serialize;

use crate::error::{CliError, OK, Output, PARTIAL};
use crate::export::{check_date, export_file_with, format_name};

/// What to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputRequest {
    /// Each file with its format, in the order they are written.
    pub files: Vec<(ExportFormat, PathBuf)>,
    /// Language of list headers and reports.
    pub language: Language,
    /// Blank result columns of a check sheet without samples, 1 to 10.
    pub blank_columns: u8,
    /// Report date for a project without one.
    pub date: Option<String>,
    /// Ballooned PDF: balloons as annotations.
    pub annotations: bool,
    /// Report template set of the user in place of the bundled one (FR-EXP-07).
    pub template: Option<TemplateSet>,
}

/// A file that was written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Written {
    /// The format as named on the command line, such as `csv`.
    pub format: String,
    /// The file.
    pub path: String,
    /// Size in bytes.
    pub bytes: usize,
    /// SHA-256 of the file.
    pub sha256: String,
}

/// A file that was not written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Failure {
    /// The format as named on the command line.
    pub format: String,
    /// The file.
    pub path: String,
    /// Why not.
    pub error: String,
}

/// What a run wrote and what failed.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Outcome {
    /// The files written.
    pub written: Vec<Written>,
    /// The files that failed.
    pub failed: Vec<Failure>,
}

/// Checks that the folder of every output exists, so a typing mistake costs nothing.
pub fn check_folders(files: &[(ExportFormat, PathBuf)]) -> Result<(), CliError> {
    for (_, path) in files {
        let folder = path.parent().filter(|p| !p.as_os_str().is_empty());
        if let Some(folder) = folder
            && !folder.is_dir()
        {
            return Err(CliError::usage(format!(
                "{}: the folder {} does not exist",
                path.display(),
                folder.display()
            )));
        }
    }
    Ok(())
}

/// Writes the files of `request` from the loaded project. `engine` is needed for a ballooned
/// PDF.
pub fn produce(file: &ProjectFile, engine: Option<&PdfEngine>, request: &OutputRequest) -> Outcome {
    let mut outcome = Outcome::default();
    for (format, path) in &request.files {
        let options = RenderOptions {
            format: *format,
            language: request.language,
            balloons: if request.annotations {
                BalloonMode::Annotations
            } else {
                BalloonMode::PageContent
            },
            blank_columns: request.blank_columns,
        };
        let result = export_file_with(
            file,
            options,
            request.template.as_ref(),
            request.date.as_deref(),
            engine,
        )
        .map_err(|e| e.to_string())
        .and_then(|bytes| {
            std::fs::write(path, &bytes)
                .map_err(|e| format!("cannot write: {e}"))
                .map(|()| bytes)
        });
        match result {
            Ok(bytes) => outcome.written.push(Written {
                format: format_name(*format).to_owned(),
                path: path.display().to_string(),
                bytes: bytes.len(),
                sha256: sha256(&bytes).to_hex(),
            }),
            Err(error) => outcome.failed.push(Failure {
                format: format_name(*format).to_owned(),
                path: path.display().to_string(),
                error,
            }),
        }
    }
    outcome
}

/// True if any file of `files` is a ballooned PDF.
pub fn needs_engine(files: &[(ExportFormat, PathBuf)]) -> bool {
    files.iter().any(|(format, _)| format.needs_drawing())
}

/// The command: loads the project at `project`, writes the files, reports them.
pub fn run(
    project: &Path,
    engine: Option<&PdfEngine>,
    request: &OutputRequest,
) -> Result<Output, CliError> {
    check_date(request.date.as_deref()).map_err(|e| CliError::usage(e.to_string()))?;
    check_folders(&request.files)?;
    let file = ProjectFile::load(project)
        .map_err(|e| CliError::usage(format!("cannot open the project: {e}")))?
        .file;
    // A report prints the stored report date; the tool reads no clock, so a project without
    // one needs `--date` (the app stores today's date at the first report export, T3.9).
    let reports = request.files.iter().any(|(f, _)| f.report().is_some());
    if reports
        && dimo_report::issue::report_date(
            &file.project.report_info,
            request.date.as_deref().unwrap_or_default(),
        )
        .trim()
        .is_empty()
    {
        return Err(CliError::usage(
            "the project has no report date; pass --date YYYY-MM-DD",
        ));
    }
    let outcome = produce(&file, engine, request);
    Ok(describe(&outcome))
}

/// The output of a run: one line per file on standard output, one per failure on standard
/// error, exit code 1 if any failed.
pub fn describe(outcome: &Outcome) -> Output {
    let mut text = String::new();
    for w in &outcome.written {
        let _ = writeln!(text, "wrote {} ({}, {} bytes)", w.path, w.format, w.bytes);
    }
    let mut errors = String::new();
    for f in &outcome.failed {
        let _ = writeln!(errors, "error: {} ({}): {}", f.path, f.format, f.error);
    }
    Output::text(text)
        .with_stderr(errors)
        .with_code(if outcome.failed.is_empty() {
            OK
        } else {
            PARTIAL
        })
}
