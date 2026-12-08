//! Spreadsheet templates with placeholders (FR-EXP-05, A.24).
//!
//! The webview never names a file: [`open_spreadsheet_template`] opens the native dialog,
//! reads the workbook in Rust and keeps it here. The Export pane shows what it found
//! ([`TemplateInfo`]) and then asks for [`export_spreadsheet_template`], which fills a copy
//! with the values of the open project and writes it where the user says. All rules are in
//! `dimo_export::template`; this module is the glue.
//!
//! The filling is fast (no rendering), so the export is one command that returns its outcome,
//! not a background job. It stores the report date of a project without one first, as every
//! report export does (T3.9), so the same project prints the same date in every file.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use dimo_core::Language;
use dimo_export::ExportFormat;
use dimo_export::template::{
    MAX_TEMPLATE_BYTES, PlaceholderUse, Problem, RowBlock, Template, TemplateError,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::dialogs::{self, DevOverride, Filter};
use crate::export::{open_with_system, open_written_file, write_file};
use crate::ipc::{CommandError, blocking};
use crate::project::{emit_patched, with_session};

/// The template the Export pane works on, read once.
#[derive(Debug)]
struct OpenTemplate {
    /// File name without directories.
    name: String,
    path: PathBuf,
    template: Arc<Template>,
}

/// The open template of the running app.
#[derive(Debug, Default)]
pub struct TemplateState {
    open: Mutex<Option<OpenTemplate>>,
}

impl TemplateState {
    fn set(&self, open: Option<OpenTemplate>) {
        *self.open.lock().unwrap_or_else(PoisonError::into_inner) = open;
    }

    fn current(&self) -> Option<(String, PathBuf, Arc<Template>)> {
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|o| (o.name.clone(), o.path.clone(), Arc::clone(&o.template)))
    }
}

/// Why a template was refused or an export did not happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SpreadsheetTemplateReason {
    /// Larger than 16 MiB.
    TooLarge,
    /// An old `.xls`, a macro workbook, a binary workbook or a file with a password.
    Unsupported,
    /// Not an `.xlsx` file.
    NotSpreadsheet,
    /// The spreadsheet is damaged.
    Damaged,
    /// The file cannot be read from the disk.
    Unreadable,
    /// The template holds something that cannot be moved with repeated rows.
    Blocked,
    /// Repeating the rows would pass the last row of a sheet.
    TooManyRows,
    /// No template is chosen.
    NoTemplate,
    /// The target is the template file itself.
    OverwritesTemplate,
    /// The template could not be filled for another reason.
    Failed,
}

impl SpreadsheetTemplateReason {
    const fn of(error: &TemplateError) -> Self {
        match error {
            TemplateError::TooLarge => Self::TooLarge,
            TemplateError::Unsupported => Self::Unsupported,
            TemplateError::NotSpreadsheet => Self::NotSpreadsheet,
            TemplateError::Damaged(_) => Self::Damaged,
            TemplateError::Refused(_) => Self::Blocked,
            TemplateError::TooManyRows => Self::TooManyRows,
            TemplateError::Data(_) | TemplateError::Write(_) => Self::Failed,
        }
    }
}

/// A template as the Export pane shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct TemplateInfo {
    /// File name without directories.
    pub name: String,
    /// The worksheet names.
    pub sheets: Vec<String>,
    /// The placeholders in order of first appearance.
    pub placeholders: Vec<PlaceholderUse>,
    /// The groups of rows that are repeated for every characteristic.
    pub blocks: Vec<RowBlock>,
    /// What is wrong with the template, in the order it was found.
    pub problems: Vec<Problem>,
    /// True if a problem stops the export.
    pub blocked: bool,
}

/// Result of choosing a template file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum TemplateOpened {
    /// The file dialog was cancelled.
    Cancelled,
    /// The file was refused; the template chosen before stays.
    Refused {
        /// Why, for the frontend to translate.
        reason: SpreadsheetTemplateReason,
        /// What is wrong, in English, naming the file: diagnostic text for the "Details" line.
        message: String,
    },
    /// The template is read and waits for the export.
    Opened {
        /// What it holds.
        info: TemplateInfo,
    },
}

/// What the user asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct TemplateExportRequest {
    /// Language of the words and of the numbers inside longer texts (D-32).
    pub language: Language,
    /// After a successful export, open the file with the system default application.
    pub open_after: bool,
}

/// How an export of a template ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum TemplateExported {
    /// The save dialog was cancelled; nothing was written.
    Cancelled,
    /// Nothing was written.
    Refused {
        /// Why.
        reason: SpreadsheetTemplateReason,
        /// What is wrong, in English: diagnostic text for the "Details" line.
        message: String,
    },
    /// The file was written.
    Done {
        /// File name of the written file, without the directory.
        file_name: String,
        /// If the request asked to open the file and that failed: why. `null` if the file was
        /// opened or not asked for.
        open_error: Option<CommandError>,
    },
}

fn state(app: &AppHandle) -> tauri::State<'_, TemplateState> {
    app.state::<TemplateState>()
}

/// The name of `path` without directories.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || "template.xlsx".to_owned(),
        |n| n.to_string_lossy().trim().to_owned(),
    )
}

/// Reads the template at `path` and keeps it as the open one.
fn read_template(state: &TemplateState, path: &Path) -> TemplateOpened {
    let name = file_name(path);
    let refused = |reason, message: String| TemplateOpened::Refused {
        reason,
        message: format!("{name}: {message}"),
    };
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_TEMPLATE_BYTES) {
        return refused(
            SpreadsheetTemplateReason::TooLarge,
            "the file is larger than 16 MiB".to_owned(),
        );
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return refused(
                SpreadsheetTemplateReason::Unreadable,
                format!("cannot read the file: {error}"),
            );
        }
    };
    let template = match Template::open(bytes) {
        Ok(template) => template,
        Err(error) => return refused(SpreadsheetTemplateReason::of(&error), error.to_string()),
    };
    let scan = template.scan().clone();
    let info = TemplateInfo {
        name: name.clone(),
        blocked: scan.blocked(),
        sheets: scan.sheets,
        placeholders: scan.placeholders,
        blocks: scan.blocks,
        problems: scan.problems,
    };
    state.set(Some(OpenTemplate {
        name,
        path: path.to_path_buf(),
        template: Arc::new(template),
    }));
    TemplateOpened::Opened { info }
}

/// Lets the user choose a template workbook, reads it and lists its placeholders, repeated
/// rows and problems (FR-EXP-05). Nothing in the project changes.
#[tauri::command]
#[specta::specta]
pub async fn open_spreadsheet_template(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<TemplateOpened, CommandError> {
    let filter = Filter {
        name: "Excel",
        extensions: &["xlsx"],
    };
    let Some(path) = dialogs::pick_file(&window, filter, DevOverride::SpreadsheetTemplate).await
    else {
        return Ok(TemplateOpened::Cancelled);
    };
    blocking(move || Ok(read_template(&state(&app), &path))).await
}

/// True if both paths name the same file, or the same path if the target does not exist yet.
fn same_target(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Fills a copy of the open template with the values of the open project and writes it where
/// the user says (FR-EXP-05). The template file is never changed.
#[tauri::command]
#[specta::specta]
pub async fn export_spreadsheet_template(
    app: AppHandle,
    window: WebviewWindow,
    request: TemplateExportRequest,
) -> Result<TemplateExported, CommandError> {
    let refused = |reason, message: &str| {
        Ok(TemplateExported::Refused {
            reason,
            message: message.to_owned(),
        })
    };
    let Some((name, template_path, template)) = state(&app).current() else {
        return refused(
            SpreadsheetTemplateReason::NoTemplate,
            "no template is chosen",
        );
    };
    if template.scan().blocked() {
        return refused(
            SpreadsheetTemplateReason::Blocked,
            "the template cannot be filled",
        );
    }
    let stem = with_session(app.clone(), |_, session| {
        if session.is_open() {
            Ok(session.file_stem())
        } else {
            Err(CommandError::NoProject)
        }
    })
    .await?;
    let template_stem = Path::new(&name)
        .file_stem()
        .map_or_else(|| "template".into(), |s| s.to_string_lossy());
    let suggested = format!("{stem}_{template_stem}.xlsx");
    let filter = Filter {
        name: "Excel",
        extensions: &["xlsx"],
    };
    let Some(path) = dialogs::save_file(&window, filter, &suggested, DevOverride::ExportDir).await
    else {
        return Ok(TemplateExported::Cancelled);
    };
    if same_target(&path, &template_path) {
        return refused(
            SpreadsheetTemplateReason::OverwritesTemplate,
            "the target is the template file",
        );
    }
    // The same preparation as a report export that is not issued: the report date is stored.
    let start = with_session(app.clone(), |_, session| {
        session.begin_export(ExportFormat::InspectionReportXlsx, false)
    })
    .await?;
    for patched in [start.lock, start.date].into_iter().flatten() {
        emit_patched(&app, patched);
    }
    let snapshot = start.snapshot;
    blocking(move || {
        let filled = match template.fill(&snapshot.source(), request.language) {
            Ok(filled) => filled,
            Err(error) => {
                tracing::warn!("cannot fill the template {name}: {error}");
                return Ok(TemplateExported::Refused {
                    reason: SpreadsheetTemplateReason::of(&error),
                    message: error.to_string(),
                });
            }
        };
        write_file(&path, &filled.bytes)?;
        let open_error = request
            .open_after
            .then(|| open_written_file(&path, "xlsx", open_with_system))
            .and_then(Result::err);
        Ok(TemplateExported::Done {
            file_name: file_name(&path),
            open_error,
        })
    })
    .await
}

/// Forgets the open template.
#[tauri::command]
#[specta::specta]
pub async fn close_spreadsheet_template(app: AppHandle) -> Result<(), CommandError> {
    state(&app).set(None);
    Ok(())
}
