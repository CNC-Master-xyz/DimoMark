//! `dimo batch`: a folder of drawings to projects and exports in one run (FR-AUT-01, M6 exit
//! criterion).
//!
//! For every drawing file of the folder (PDF, JPEG, PNG, TIFF; not subfolders), in file name
//! order: make the project like `dimo new`, run the detection like `dimo detect` and store its
//! proposals as pending proposals (never accepted, rule 3), save `<out>/<name>.dimo`, then write
//! the exports and reports asked for next to it as `<name>_characteristics.json` and so on
//! ([`ExportFormat::file_name`]). A file that fails does not stop the run; the run ends with a
//! summary, and exit code 1 if any file failed. The same folder and options give the same
//! files (set `SOURCE_DATE_EPOCH` to fix the time written into the projects).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use dimo_core::{DrawingSource, Language, ReportFormat};
use dimo_export::ExportFormat;
use dimo_io::project::ProjectFile;
use dimo_pdf::PdfEngine;
use dimo_report::ReportDocument;
use serde::Serialize;

use crate::detect::{detect_sheets, store_proposals};
use crate::env::CliEnvironment;
use crate::error::{CliError, OK, Output, PARTIAL};
use crate::outputs::{OutputRequest, Written, produce};
use crate::project::{NewOptions, prepare};

/// The `format` value of the JSON summary.
pub const FORMAT: &str = "dimo.batch";

/// The `format_version` of the JSON summary.
pub const FORMAT_VERSION: u32 = 1;

/// Extensions of the drawing files a batch reads, lower case.
pub const DRAWING_EXTENSIONS: [&str; 6] = ["pdf", "jpg", "jpeg", "png", "tif", "tiff"];

/// What a batch does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchOptions {
    /// How every project starts.
    pub new: NewOptions,
    /// The list and drawing exports to write for every project.
    pub exports: Vec<ExportFormat>,
    /// The reports to write for every project.
    pub reports: Vec<ReportDocument>,
    /// The file format of the reports.
    pub report_format: ReportFormat,
    /// Language of list headers and reports.
    pub language: Language,
    /// Blank result columns of a check sheet, 1 to 10.
    pub blank_columns: u8,
    /// Report date of projects without one (`YYYY-MM-DD`); reports need it.
    pub date: Option<String>,
    /// Ballooned PDF: balloons as annotations.
    pub annotations: bool,
}

/// What happened to one drawing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileResult {
    /// File name of the drawing.
    pub file: String,
    /// `ok` or `failed`.
    pub status: &'static str,
    /// The project file, if it was written.
    pub project: Option<String>,
    /// Number of sheets, if the drawing was read.
    pub sheets: Option<usize>,
    /// Proposals stored in the project as pending proposals.
    pub proposals: usize,
    /// Text runs of the drawing areas that no proposal covers.
    pub uncovered_text: u32,
    /// `not built in`, `sheet` or `skipped` (a photo or scan has no detection).
    pub detection: String,
    /// The exports and reports written.
    pub outputs: Vec<Written>,
    /// What failed, in order. Empty for `ok`.
    pub errors: Vec<String>,
}

/// The summary of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BatchReport {
    /// Always `dimo.batch`.
    pub format: &'static str,
    /// Version of this format, currently 1.
    pub format_version: u32,
    /// The folder of drawings, as given.
    pub folder: String,
    /// The output folder, as given.
    pub out: String,
    /// One entry per drawing, in file name order.
    pub files: Vec<FileResult>,
    /// Number of files with status `ok`.
    pub ok: usize,
    /// Number of files with status `failed`.
    pub failed: usize,
}

/// The drawing files of `folder`, sorted by file name.
pub fn drawing_files(folder: &Path) -> Result<Vec<PathBuf>, CliError> {
    let entries = std::fs::read_dir(folder)
        .map_err(|e| CliError::usage(format!("cannot read {}: {e}", folder.display())))?;
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| {
            path.extension().is_some_and(|e| {
                DRAWING_EXTENSIONS
                    .iter()
                    .any(|known| e.eq_ignore_ascii_case(known))
            })
        })
        .collect();
    files.sort_by_key(|path| name_of(path));
    Ok(files)
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Runs the batch: every drawing of `folder`, projects and files into `out` (created if
/// missing).
pub fn run_batch(
    engine: &PdfEngine,
    folder: &Path,
    out: &Path,
    options: &BatchOptions,
    env: &CliEnvironment,
) -> Result<BatchReport, CliError> {
    crate::export::check_date(options.date.as_deref())
        .map_err(|e| CliError::usage(e.to_string()))?;
    let drawings = drawing_files(folder)?;
    std::fs::create_dir_all(out)
        .map_err(|e| CliError::usage(format!("cannot create {}: {e}", out.display())))?;
    let mut stems = BTreeSet::new();
    let mut files = Vec::new();
    for drawing in &drawings {
        let mut result = FileResult {
            file: name_of(drawing),
            status: "ok",
            project: None,
            sheets: None,
            proposals: 0,
            uncovered_text: 0,
            detection: "skipped".to_owned(),
            outputs: Vec::new(),
            errors: Vec::new(),
        };
        let stem = stem_of(drawing);
        if stems.insert(stem.clone()) {
            // Every file starts with the same IDs, so a project does not depend on its place.
            process(
                engine,
                drawing,
                out,
                &stem,
                options,
                &mut env.clone(),
                &mut result,
            );
        } else {
            result.errors.push(format!(
                "another drawing of the folder has the name {stem}; its files would be replaced"
            ));
        }
        if !result.errors.is_empty() {
            result.status = "failed";
        }
        files.push(result);
    }
    let failed = files.iter().filter(|f| f.status == "failed").count();
    Ok(BatchReport {
        format: FORMAT,
        format_version: FORMAT_VERSION,
        folder: folder.display().to_string(),
        out: out.display().to_string(),
        ok: files.len() - failed,
        failed,
        files,
    })
}

/// One drawing: new, detect, save, export. Failures go into `result.errors`.
fn process(
    engine: &PdfEngine,
    drawing: &Path,
    out: &Path,
    stem: &str,
    options: &BatchOptions,
    env: &mut CliEnvironment,
    result: &mut FileResult,
) {
    let project_path = out.join(format!("{stem}.dimo"));
    let mut prepared = match prepare(engine, drawing, &options.new, env) {
        Ok(prepared) => prepared,
        Err(e) => {
            result.errors.push(e.to_string());
            return;
        }
    };
    result.sheets = Some(prepared.report.sheets);

    let project = prepared.session.project().clone();
    let is_image = project
        .current_revision()
        .is_some_and(|r| matches!(r.source, DrawingSource::Image { .. }));
    if !is_image && let Some(bytes) = prepared.session.current_drawing().map(<[u8]>::to_vec) {
        match detect_sheets(engine, &project, &bytes, None) {
            Ok((detection, sheets)) => {
                result.detection = detection;
                result.uncovered_text = sheets.iter().map(|s| s.uncovered_text).sum();
                match store_proposals(&mut prepared.session, env, &sheets) {
                    Ok(count) => result.proposals = count,
                    Err(e) => result.errors.push(e.to_string()),
                }
            }
            Err(e) => result.errors.push(format!("detection: {e}")),
        }
    }

    match prepared.save(&project_path, options.new.force, env) {
        Ok(_) => result.project = Some(project_path.display().to_string()),
        Err(e) => {
            result.errors.push(e.to_string());
            return;
        }
    }

    let formats: Vec<ExportFormat> = options
        .exports
        .iter()
        .copied()
        .chain(
            options
                .reports
                .iter()
                .map(|kind| ExportFormat::report_export(*kind, options.report_format)),
        )
        .collect();
    if formats.is_empty() {
        return;
    }
    let file = match ProjectFile::load(&project_path) {
        Ok(loaded) => loaded.file,
        Err(e) => {
            result
                .errors
                .push(format!("cannot read the project again: {e}"));
            return;
        }
    };
    let request = OutputRequest {
        files: formats
            .into_iter()
            .map(|format| (format, out.join(format.file_name(stem))))
            .collect(),
        language: options.language,
        blank_columns: options.blank_columns,
        date: options.date.clone(),
        annotations: options.annotations,
    };
    let outcome = produce(&file, Some(engine), &request);
    result.outputs = outcome.written;
    for failure in outcome.failed {
        result.errors.push(format!(
            "{} ({}): {}",
            failure.path, failure.format, failure.error
        ));
    }
}

/// The summary as JSON text: pretty printed, final newline.
pub fn to_json(report: &BatchReport) -> String {
    let mut text = serde_json::to_string_pretty(report).unwrap_or_default();
    text.push('\n');
    text
}

/// The summary as a table for people.
pub fn to_text(report: &BatchReport) -> String {
    let rows: Vec<[String; 6]> = report
        .files
        .iter()
        .map(|f| {
            [
                f.file.clone(),
                f.status.to_owned(),
                f.sheets.map(|s| s.to_string()).unwrap_or_default(),
                f.proposals.to_string(),
                f.uncovered_text.to_string(),
                f.outputs.len().to_string(),
            ]
        })
        .collect();
    let head = [
        "File",
        "Status",
        "Sheets",
        "Proposals",
        "Uncovered",
        "Outputs",
    ];
    let widths: Vec<usize> = (0..head.len())
        .map(|i| {
            rows.iter()
                .map(|row| row[i].chars().count())
                .chain([head[i].len()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: &[&str]| {
        let mut text = String::new();
        for (cell, width) in cells.iter().zip(&widths) {
            text.push_str(cell);
            text.push_str(&" ".repeat(width - cell.chars().count() + 2));
        }
        text.truncate(text.trim_end().len());
        text.push('\n');
        text
    };
    let mut text = line(&head);
    for row in &rows {
        let cells: Vec<&str> = row.iter().map(String::as_str).collect();
        text.push_str(&line(&cells));
    }
    let _ = writeln!(
        text,
        "{} files, {} ok, {} failed",
        report.files.len(),
        report.ok,
        report.failed
    );
    text
}

/// The errors of a run, one line each, for standard error.
pub fn error_lines(report: &BatchReport) -> String {
    let mut text = String::new();
    for file in &report.files {
        for error in &file.errors {
            let _ = writeln!(text, "error: {}: {error}", file.file);
        }
    }
    text
}

/// The `batch` command: runs, prints the table or the JSON summary, exit code 1 if any file
/// failed or the folder holds no drawing.
pub fn run(
    engine: &PdfEngine,
    folder: &Path,
    out: &Path,
    options: &BatchOptions,
    json: bool,
    env: &CliEnvironment,
) -> Result<Output, CliError> {
    let report = run_batch(engine, folder, out, options, env)?;
    let mut stderr = error_lines(&report);
    let mut code = if report.failed == 0 { OK } else { PARTIAL };
    if report.files.is_empty() {
        let _ = writeln!(
            stderr,
            "error: no drawing files (PDF, JPEG, PNG, TIFF) in {}",
            folder.display()
        );
        code = PARTIAL;
    }
    let text = if json {
        to_json(&report)
    } else {
        to_text(&report)
    };
    Ok(Output::text(text).with_stderr(stderr).with_code(code))
}
