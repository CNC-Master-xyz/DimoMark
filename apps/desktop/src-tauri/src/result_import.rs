//! Result import from CSV and spreadsheet files (FR-MEA-04, A.4).
//!
//! The webview never names a file: [`open_result_file`] opens the native dialog, reads the file
//! in Rust and keeps its cells here. The dialog of the frontend then asks for a preview with a
//! mapping as often as the user changes it ([`preview_result_import`]) and applies it
//! ([`apply_result_import`]) as one undo step. All rules are in `dimo_core::result_import`
//! (planning) and `dimo_io::results_file` (reading); this module is the glue and the per user
//! list of saved mappings, kept in `result-import-profiles.json` next to the recent projects.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use dimo_core::result_import::{MAX_PROFILES, check_profile_name};
use dimo_core::{
    ConflictPolicy, ImportMapping, ImportPreview, ImportProfile, ResultTable, plan_import,
    suggest_mapping,
};
use dimo_io::qif::{self, QifError, QifTargets};
use dimo_io::results_file::{FileKind, MAX_FILE_BYTES, ResultFileError, read_result_file_for};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::dialogs::{self, DevOverride, Filter};
use crate::fsio::{JsonStore, Stored};
use crate::ipc::{ArgumentReason, CommandError};
use crate::project::{emit_patched, with_session};
use crate::session::ProjectPatched;

/// File name of the saved mappings in the app config directory.
pub const PROFILES_FILE: &str = "result-import-profiles.json";

/// Rows and columns of the file shown in the dialog.
const EXCERPT_ROWS: usize = 12;
const EXCERPT_COLUMNS: usize = 16;

/// Longest file name the project command accepts, in bytes.
const MAX_NAME_BYTES: usize = 255;

/// The saved mappings of the user, in the order they were saved.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileList {
    /// The mappings.
    #[serde(default)]
    pub profiles: Vec<ImportProfile>,
}

impl ProfileList {
    /// Saves `mapping` under `name`, replacing a mapping of the same name.
    pub fn save(&mut self, name: &str, mapping: ImportMapping) -> Result<(), CommandError> {
        let name = check_profile_name(name)
            .map_err(|e| CommandError::argument(ArgumentReason::ProfileName, e))?;
        if !mapping.is_sane() {
            return Err(CommandError::argument(
                ArgumentReason::Request,
                "the mapping names a column or row that does not exist",
            ));
        }
        if let Some(profile) = self.profiles.iter_mut().find(|p| p.name == name) {
            profile.mapping = mapping;
        } else if self.profiles.len() >= MAX_PROFILES {
            return Err(CommandError::argument(
                ArgumentReason::ProfileName,
                format_args!("at most {MAX_PROFILES} mappings can be saved"),
            ));
        } else {
            self.profiles.push(ImportProfile { name, mapping });
        }
        Ok(())
    }

    /// Removes the mapping called `name`; true if there was one.
    pub fn delete(&mut self, name: &str) -> bool {
        let before = self.profiles.len();
        self.profiles.retain(|p| p.name != name);
        self.profiles.len() != before
    }
}

impl Stored for ProfileList {
    /// Drops mappings with a bad name or column, repeated names and everything past the limit.
    fn repaired(mut self) -> Self {
        let mut seen = std::collections::BTreeSet::new();
        self.profiles.retain(|p| {
            check_profile_name(&p.name).is_ok_and(|n| n == p.name)
                && p.mapping.is_sane()
                && seen.insert(p.name.clone())
        });
        self.profiles.truncate(MAX_PROFILES);
        self
    }
}

/// The file the import dialog works on, read once.
#[derive(Debug)]
struct OpenFile {
    name: String,
    table: Arc<ResultTable>,
}

/// The saved mappings and the open result file of the running app.
#[derive(Debug)]
pub struct ResultImportState {
    profiles: JsonStore<ProfileList>,
    file: Mutex<Option<OpenFile>>,
}

impl ResultImportState {
    /// Loads the mappings from `path`; without a path they live for this run only.
    pub fn load(path: Option<PathBuf>) -> Self {
        Self {
            profiles: JsonStore::load(path),
            file: Mutex::new(None),
        }
    }

    fn change<T>(
        &self,
        change: impl FnOnce(&mut ProfileList) -> Result<T, CommandError>,
    ) -> Result<Vec<ImportProfile>, CommandError> {
        let (result, written) = self.profiles.update(change);
        result?;
        if let (Err(error), Some(path)) = (written, self.profiles.path()) {
            // The mappings are a convenience: a write error must not fail the action.
            tracing::warn!("cannot write {}: {error}", path.display());
        }
        Ok(self.list())
    }

    fn list(&self) -> Vec<ImportProfile> {
        self.profiles.read(|l| l.profiles.clone())
    }

    fn set_file(&self, file: Option<OpenFile>) {
        *self.file.lock().unwrap_or_else(PoisonError::into_inner) = file;
    }

    fn file(&self) -> Result<(String, Arc<ResultTable>), CommandError> {
        self.file
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|f| (f.name.clone(), Arc::clone(&f.table)))
            .ok_or_else(|| {
                CommandError::argument(ArgumentReason::ImportFile, "no result file is open")
            })
    }
}

/// What kind of file the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ResultFileKind {
    /// Delimited text (CSV).
    Text,
    /// A spreadsheet (`.xlsx`), first sheet.
    Spreadsheet,
    /// A QIF document (FR-MEA-05): self describing, so the dialog has no mapping step.
    Qif,
}

/// Why a result file was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ResultFileReason {
    /// Larger than 16 MiB.
    TooLarge,
    /// More than 100000 rows.
    TooManyRows,
    /// Binary data, neither text nor a spreadsheet.
    NotText,
    /// An old spreadsheet format (`.xls`).
    Unsupported,
    /// The spreadsheet is damaged.
    Damaged,
    /// The file cannot be read from the disk.
    Unreadable,
    /// Not a readable QIF document: not well formed XML, another root element or nested too
    /// deeply.
    NotQif,
    /// A QIF document without measurement results, for example a plan.
    QifNoResults,
    /// A QIF document in a unit that is not read.
    QifUnit,
    /// A QIF document with a document type declaration, which is refused.
    QifDtd,
}

impl ResultFileReason {
    fn of(error: &ResultFileError) -> Self {
        match error {
            ResultFileError::TooLarge => Self::TooLarge,
            ResultFileError::TooManyRows => Self::TooManyRows,
            ResultFileError::NotText => Self::NotText,
            ResultFileError::Unsupported => Self::Unsupported,
            ResultFileError::Damaged(_) => Self::Damaged,
            ResultFileError::Qif(QifError::Dtd) => Self::QifDtd,
            ResultFileError::Qif(QifError::NoResults) => Self::QifNoResults,
            ResultFileError::Qif(QifError::Unit(_)) => Self::QifUnit,
            ResultFileError::Qif(_) => Self::NotQif,
        }
    }
}

/// A result file as the import dialog shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ResultFileInfo {
    /// File name without directories.
    pub name: String,
    /// Text or spreadsheet.
    pub kind: ResultFileKind,
    /// The delimiter of a text file (`,`, `;` or a tab), `null` for a spreadsheet.
    pub delimiter: Option<String>,
    /// Number of rows.
    pub rows: u32,
    /// Number of columns of the widest row.
    pub columns: u32,
    /// The first rows and columns, long cells cut.
    pub excerpt: Vec<Vec<String>>,
    /// The mapping Rust suggests from the header row.
    pub suggested: ImportMapping,
    /// The saved mappings of the user.
    pub profiles: Vec<ImportProfile>,
}

/// Result of choosing a result file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ResultFileOpened {
    /// The file dialog was cancelled.
    Cancelled,
    /// The file was refused; nothing changed.
    Refused {
        /// Why, for the frontend to translate.
        reason: ResultFileReason,
        /// What is wrong, in English, naming the file: diagnostic text for the "Details" line.
        message: String,
    },
    /// The file is read and waits for a mapping.
    Opened {
        /// The file.
        file: ResultFileInfo,
    },
}

/// What an applied import did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ResultImportApplied {
    /// The change as one undo step, also sent as `project-patched`; `null` if there was
    /// nothing to write (the mapping does not fit or every value was left out).
    pub patched: Option<ProjectPatched>,
    /// Results written.
    pub results: u32,
    /// Parts created.
    pub new_parts: u32,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The name of `path` as the command takes it: no directories, trimmed, at most 255 bytes.
fn file_name(path: &Path) -> String {
    let name = path.file_name().map_or_else(
        || "results".to_owned(),
        |n| n.to_string_lossy().trim().to_owned(),
    );
    let mut name: String = name.replace(['/', '\\'], "_");
    while name.len() > MAX_NAME_BYTES {
        name.pop();
    }
    if name.is_empty() {
        "results".to_owned()
    } else {
        name
    }
}

/// Reads the file at `path` and describes it for the dialog. A QIF document is matched against
/// `targets`, the characteristics of the open project.
fn read_file(state: &ResultImportState, path: &Path, targets: &QifTargets) -> ResultFileOpened {
    let name = file_name(path);
    let refused = |reason, message: String| ResultFileOpened::Refused {
        reason,
        message: format!("{name}: {message}"),
    };
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_FILE_BYTES) {
        return refused(
            ResultFileReason::TooLarge,
            "the file is larger than 16 MiB".to_owned(),
        );
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return refused(
                ResultFileReason::Unreadable,
                format!("cannot read the file: {error}"),
            );
        }
    };
    let file = match read_result_file_for(&bytes, targets) {
        Ok(file) => file,
        Err(error) => return refused(ResultFileReason::of(&error), error.to_string()),
    };
    let (kind, delimiter) = match file.kind {
        FileKind::Text { delimiter, .. } => (ResultFileKind::Text, Some(delimiter.to_string())),
        FileKind::Spreadsheet => (ResultFileKind::Spreadsheet, None),
        FileKind::Qif => (ResultFileKind::Qif, None),
    };
    // A QIF document needs no mapping: its table has a fixed layout.
    let suggested = if kind == ResultFileKind::Qif {
        qif::import_mapping()
    } else {
        suggest_mapping(&file.table)
    };
    let info = ResultFileInfo {
        name: name.clone(),
        kind,
        delimiter,
        rows: count(file.table.row_count()),
        columns: count(file.table.width()),
        excerpt: file.table.excerpt(EXCERPT_ROWS, EXCERPT_COLUMNS),
        suggested,
        profiles: state.list(),
    };
    state.set_file(Some(OpenFile {
        name,
        table: Arc::new(file.table),
    }));
    ResultFileOpened::Opened { file: info }
}

fn state(app: &AppHandle) -> tauri::State<'_, ResultImportState> {
    app.state::<ResultImportState>()
}

/// Lets the user choose a result file (CSV, spreadsheet or QIF), reads it and suggests a mapping
/// from its header row (FR-MEA-04, FR-MEA-05; a QIF document brings its own layout). Needs an open project. A refused file is reported with its
/// reason; nothing in the project changes.
#[tauri::command]
#[specta::specta]
pub async fn open_result_file(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<ResultFileOpened, CommandError> {
    let targets = with_session(app.clone(), |_, session| {
        session
            .project()
            .map(QifTargets::of)
            .ok_or(CommandError::NoProject)
    })
    .await?;
    let filter = Filter {
        name: "CSV, Excel, QIF",
        extensions: &["csv", "txt", "tsv", "xlsx", "qif", "xml"],
    };
    let Some(path) = dialogs::pick_file(&window, filter, DevOverride::ImportResults).await else {
        return Ok(ResultFileOpened::Cancelled);
    };
    crate::ipc::blocking(move || Ok(read_file(&state(&app), &path, &targets))).await
}

/// What importing the open result file with `mapping` would do (FR-MEA-04): matched and left
/// out rows, bad values and the cells that would overwrite a result. Nothing changes.
#[tauri::command]
#[specta::specta]
pub async fn preview_result_import(
    app: AppHandle,
    mapping: ImportMapping,
    policy: ConflictPolicy,
) -> Result<ImportPreview, CommandError> {
    let (_, table) = state(&app).file()?;
    with_session(app, move |_, session| {
        let project = session.project().ok_or(CommandError::NoProject)?;
        Ok(plan_import(project, &table, &mapping, policy).preview)
    })
    .await
}

/// Imports the open result file with `mapping` as one undo step (FR-MEA-04). The plan is made
/// again against the project as it is now. A cell with a different result is kept or replaced
/// by `policy`; nothing is overwritten otherwise.
#[tauri::command]
#[specta::specta]
pub async fn apply_result_import(
    app: AppHandle,
    mapping: ImportMapping,
    policy: ConflictPolicy,
) -> Result<ResultImportApplied, CommandError> {
    let (name, table) = state(&app).file()?;
    with_session(app, move |app, session| {
        let project = session.project().ok_or(CommandError::NoProject)?;
        let plan = plan_import(project, &table, &mapping, policy);
        let applied = ResultImportApplied {
            patched: None,
            results: count(plan.results.len()),
            new_parts: count(plan.samples.len()),
        };
        let Some(command) = plan.command(&name) else {
            return Ok(ResultImportApplied {
                results: 0,
                new_parts: 0,
                ..applied
            });
        };
        let patched = emit_patched(app, session.execute(command)?);
        Ok(ResultImportApplied {
            patched: Some(patched),
            ..applied
        })
    })
    .await
}

/// Forgets the open result file, after the dialog closed.
#[tauri::command]
#[specta::specta]
pub async fn close_result_import(app: AppHandle) -> Result<(), CommandError> {
    state(&app).set_file(None);
    Ok(())
}

/// The saved mappings of the user.
#[tauri::command]
#[specta::specta]
pub async fn result_import_profiles(app: AppHandle) -> Result<Vec<ImportProfile>, CommandError> {
    crate::ipc::blocking(move || Ok(state(&app).list())).await
}

/// Saves `mapping` under `name` for this user, replacing a mapping of that name. Returns the
/// list. The mappings are not part of any project.
#[tauri::command]
#[specta::specta]
pub async fn save_result_import_profile(
    app: AppHandle,
    name: String,
    mapping: ImportMapping,
) -> Result<Vec<ImportProfile>, CommandError> {
    crate::ipc::blocking(move || state(&app).change(|l| l.save(&name, mapping))).await
}

/// Removes the saved mapping called `name`. Returns the list.
#[tauri::command]
#[specta::specta]
pub async fn delete_result_import_profile(
    app: AppHandle,
    name: String,
) -> Result<Vec<ImportProfile>, CommandError> {
    crate::ipc::blocking(move || {
        state(&app).change(|l| {
            l.delete(&name);
            Ok(())
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsio::{load_json, save_json};

    fn mapping(column: u32) -> ImportMapping {
        ImportMapping {
            characteristic_column: column,
            ..ImportMapping::default()
        }
    }

    #[test]
    fn profiles_are_saved_replaced_and_deleted() {
        let mut list = ProfileList::default();
        list.save("  CMM run ", mapping(1)).unwrap();
        list.save("Other", mapping(2)).unwrap();
        list.save("CMM run", mapping(3)).unwrap();
        assert_eq!(
            list.profiles
                .iter()
                .map(|p| (p.name.as_str(), p.mapping.characteristic_column))
                .collect::<Vec<_>>(),
            [("CMM run", 3), ("Other", 2)]
        );
        assert!(list.delete("Other"));
        assert!(!list.delete("Other"));
        for bad in ["", "   ", &"x".repeat(61)] {
            assert!(
                matches!(
                    list.save(bad, mapping(1)),
                    Err(CommandError::InvalidArgument {
                        reason: ArgumentReason::ProfileName,
                        ..
                    })
                ),
                "{bad:?}"
            );
        }
        let insane = ImportMapping {
            serial_column: 5000,
            ..ImportMapping::default()
        };
        assert!(list.save("x", insane).is_err());
        for i in 0..MAX_PROFILES {
            let _ = list.save(&format!("p{i}"), mapping(0));
        }
        assert_eq!(list.profiles.len(), MAX_PROFILES);
        assert!(list.save("one too many", mapping(0)).is_err());
        assert!(
            list.save("p1", mapping(7)).is_ok(),
            "replacing is still fine"
        );
    }

    /// The file is per user and survives a restart; a damaged entry is dropped, not the rest.
    #[test]
    fn profiles_survive_a_restart_and_repair_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PROFILES_FILE);
        let mut list = ProfileList::default();
        list.save("A", mapping(1)).unwrap();
        list.save("B", mapping(2)).unwrap();
        save_json(&path, &list).unwrap();
        assert_eq!(load_json::<ProfileList>(&path), list);

        let mut text = std::fs::read_to_string(&path).unwrap();
        text = text.replace("\"B\"", "\"A\""); // a repeated name
        std::fs::write(&path, text).unwrap();
        let loaded = load_json::<ProfileList>(&path);
        assert_eq!(loaded.profiles.len(), 1);
        assert_eq!(loaded.profiles[0].mapping.characteristic_column, 1);

        std::fs::write(&path, "not json").unwrap();
        assert_eq!(load_json::<ProfileList>(&path), ProfileList::default());
    }

    #[test]
    fn a_result_file_is_read_and_kept_for_the_dialog() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run 7.csv");
        std::fs::write(&path, "Merkmal-Nr.;1;2\n1;7,5;7,6\n").unwrap();
        let state = ResultImportState::load(None);
        assert!(state.file().is_err(), "no file before the first pick");
        let ResultFileOpened::Opened { file } = read_file(&state, &path, &QifTargets::default())
        else {
            panic!("not opened");
        };
        assert_eq!(file.name, "run 7.csv");
        assert_eq!(file.delimiter.as_deref(), Some(";"));
        assert_eq!((file.rows, file.columns), (2, 3));
        assert_eq!(file.excerpt[1], ["1", "7,5", "7,6"]);
        assert_eq!(file.suggested.first_value_column, 1);
        assert_eq!(state.file().unwrap().0, "run 7.csv");

        let binary = dir.path().join("x.csv");
        std::fs::write(&binary, [1u8, 0, 2]).unwrap();
        assert!(matches!(
            read_file(&state, &binary, &QifTargets::default()),
            ResultFileOpened::Refused {
                reason: ResultFileReason::NotText,
                ..
            }
        ));
        let missing = dir.path().join("missing.csv");
        assert!(matches!(
            read_file(&state, &missing, &QifTargets::default()),
            ResultFileOpened::Refused {
                reason: ResultFileReason::Unreadable,
                ..
            }
        ));
        assert_eq!(
            state.file().unwrap().0,
            "run 7.csv",
            "a refusal keeps the open file"
        );
    }

    /// A QIF document needs no mapping (FR-MEA-05): the dialog gets the fixed one, and the
    /// refusals of the reader reach the frontend as their own reasons.
    #[test]
    fn a_qif_document_is_opened_with_its_own_mapping() {
        let dir = tempfile::tempdir().unwrap();
        let state = ResultImportState::load(None);
        let targets = QifTargets::default();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let results = write(
            "run.qif",
            "<?xml version=\"1.0\"?><QIFDocument><Characteristics><CharacteristicItems>\
             <LinearCharacteristicItem id=\"1\"><Name>7</Name></LinearCharacteristicItem>\
             </CharacteristicItems></Characteristics><MeasurementResultsSet><MeasurementResults>\
             <InspectionTraceability><SerialNumber>A-1</SerialNumber></InspectionTraceability>\
             <LinearCharacteristicMeasurement><CharacteristicItemId>1</CharacteristicItemId>\
             <Value>12.5</Value></LinearCharacteristicMeasurement>\
             </MeasurementResults></MeasurementResultsSet></QIFDocument>",
        );
        let ResultFileOpened::Opened { file } = read_file(&state, &results, &targets) else {
            panic!("not opened");
        };
        assert_eq!(file.kind, ResultFileKind::Qif);
        assert_eq!(file.delimiter, None);
        assert_eq!(file.suggested, qif::import_mapping());
        assert_eq!(file.excerpt[1], ["7", "A-1", "12.5"]);

        let reason = |text: &str| match read_file(&state, &write("x.qif", text), &targets) {
            ResultFileOpened::Refused { reason, .. } => reason,
            other => panic!("not refused: {other:?}"),
        };
        assert_eq!(reason("<QIFDocument/>"), ResultFileReason::QifNoResults);
        assert_eq!(reason("<other/>"), ResultFileReason::NotQif);
        assert_eq!(reason("<QIFDocument><a>"), ResultFileReason::NotQif);
        assert_eq!(
            reason("<!DOCTYPE QIFDocument [<!ENTITY e \"x\">]><QIFDocument>&e;</QIFDocument>"),
            ResultFileReason::QifDtd
        );
    }

    #[test]
    fn file_names_fit_the_command() {
        assert_eq!(file_name(Path::new("/a/b/run.csv")), "run.csv");
        assert_eq!(file_name(Path::new("/")), "results");
        let long = format!("/a/{}.csv", "x".repeat(300));
        assert_eq!(file_name(Path::new(&long)).len(), 255);
    }
}
