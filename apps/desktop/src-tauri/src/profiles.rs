//! Customer profiles of the user (FR-SET-01, FR-SET-02): the library in the app data folder,
//! saving the settings of the open project as a profile, applying a profile to the open project
//! and the report a profile preselects.
//!
//! The rules live in the crates: [`dimo_io::profile_library`] (files, names, ids),
//! [`dimo_core::Profile`] (what a profile sets, the preview of an application),
//! [`dimo_tolerance::profile`] (the general tolerance designation) and
//! [`dimo_export`] (template names). This module reads the project, runs them, shows the file
//! dialogs and sends `ApplyProfile` through the session, so an application is one undo step and
//! journaled. The webview names library entries by id and never a path (NFR-SEC-01).

use std::path::PathBuf;

use dimo_core::{Command, Profile, ProfilePreview, ProfileSkip, SkipReason};
use dimo_io::profile_library::{LibraryEntry, ProfileLibrary};
use dimo_report::ReportDocument;
use dimo_tolerance::{TableSet, designation_of, designation_options, resolve_general};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::dialogs::{self, DevOverride, Filter};
use crate::ipc::{CommandError, ProfileReason};
use crate::project::{emit_patched, with_session};
use crate::session::{AppSession, ProjectPatched};
use crate::tolerance::{GeneralOffer, general_key, offer_since, tables_unavailable};

/// Folder of the library in the app data directory.
pub const PROFILES_FOLDER: &str = "profiles";

/// The library of the running app.
#[derive(Debug)]
pub struct ProfileState {
    library: ProfileLibrary,
}

impl ProfileState {
    /// The library in `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            library: ProfileLibrary::new(dir),
        }
    }
}

fn library(app: &AppHandle) -> ProfileLibrary {
    app.state::<ProfileState>().library.clone()
}

const FILTER: Filter = Filter {
    name: "TOML",
    extensions: &["toml"],
};

/// Why a file of the library is listed but cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ProfileProblem {
    /// Why.
    pub reason: ProfileReason,
    /// What is wrong, in English, naming the key where there is one: for the "Details" line.
    pub message: String,
}

/// One file of the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ProfileEntry {
    /// File name without the extension; names the entry in every command.
    pub id: String,
    /// The profile, `null` if the file cannot be used.
    pub profile: Option<Profile>,
    /// Why the file cannot be used, `null` for a profile.
    pub problem: Option<ProfileProblem>,
}

impl From<LibraryEntry> for ProfileEntry {
    fn from(entry: LibraryEntry) -> Self {
        match entry.profile {
            Ok(profile) => Self {
                id: entry.id,
                profile: Some(profile),
                problem: None,
            },
            Err(error) => Self {
                id: entry.id,
                profile: None,
                problem: Some(ProfileProblem {
                    reason: ProfileReason::of(&error),
                    message: error.to_string(),
                }),
            },
        }
    }
}

/// The entries of the library, profiles by name, then the files that cannot be used.
pub fn entries(library: &ProfileLibrary) -> Vec<ProfileEntry> {
    library.list().into_iter().map(Into::into).collect()
}

/// A general tolerance the profile editor offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct GeneralOption {
    /// The designation as it is stored in the profile, such as `ISO 2768-mK`.
    pub text: String,
    /// True if a table it uses is a draft (D-43).
    pub draft: bool,
}

/// What the profile editor chooses from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ProfileChoices {
    /// The designations this build can resolve completely.
    pub general: Vec<GeneralOption>,
    /// The report templates this build has, by the name a profile lists them under, in menu
    /// order.
    pub templates: Vec<String>,
}

/// The choices of the profile editor.
pub fn choices() -> Result<ProfileChoices, CommandError> {
    let tables = TableSet::shipped_shared().map_err(tables_unavailable)?;
    Ok(ProfileChoices {
        general: designation_options(tables)
            .into_iter()
            .map(|o| GeneralOption {
                text: o.text,
                draft: o.draft,
            })
            .collect(),
        templates: dimo_export::REPORT_DOCUMENTS
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .collect(),
    })
}

/// Result of saving a profile of the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ProfileSaved {
    /// ID of the saved profile (it changes when the name does).
    pub id: String,
    /// The library after the change.
    pub entries: Vec<ProfileEntry>,
    /// Parts of the settings the profile file cannot hold (saving the open project only).
    pub skipped: Vec<ProfileSkip>,
}

/// Stores `profile` as a new library entry (`id` `None`) or replaces the entry `id`.
pub fn save(
    library: &ProfileLibrary,
    id: Option<&str>,
    profile: &Profile,
) -> Result<ProfileSaved, CommandError> {
    let id = match id {
        Some(id) => library.update(id, profile)?,
        None => library.create(profile)?,
    };
    Ok(ProfileSaved {
        id,
        entries: entries(library),
        skipped: Vec::new(),
    })
}

/// Saves the settings of the open project as a new profile `name` (FR-SET-01). The report
/// the user has chosen, `report`, becomes the profile's template unless the project's own
/// profile lists some.
pub fn save_from_project(
    session: &AppSession,
    library: &ProfileLibrary,
    name: &str,
    report: ReportDocument,
) -> Result<ProfileSaved, CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let tolerance = &project.settings.tolerance;
    let written = designation_of(
        tolerance.general.as_ref(),
        tolerance.general_geometric.as_ref(),
    );
    let mut profile = Profile::from_project(project, name, &written.text);
    if profile.export.templates.is_empty() {
        profile
            .export
            .templates
            .push(dimo_export::template_of_report(report).to_owned());
    }
    let mut saved = save(library, None, &profile)?;
    saved.skipped = written
        .lost
        .into_iter()
        .map(|setting| ProfileSkip {
            setting,
            reason: SkipReason::NotExpressible,
        })
        .collect();
    Ok(saved)
}

/// The general tolerance of `profile` resolved against the tables of this build, and the
/// preview of applying it to the open project.
fn resolved(
    session: &AppSession,
    profile: &Profile,
    tables: &TableSet,
) -> Result<(dimo_tolerance::GeneralResolution, ProfilePreview), CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let resolution = resolve_general(&profile.tolerance.default_general, tables);
    let preview = profile.preview(
        project,
        resolution.general.as_ref(),
        resolution.general_geometric.as_ref(),
        &resolution.skipped,
    );
    Ok((resolution, preview))
}

/// What applying the library profile `id` to the open project would change and leave out.
pub fn preview(
    session: &AppSession,
    library: &ProfileLibrary,
    id: &str,
) -> Result<ProfilePreview, CommandError> {
    let tables = TableSet::shipped_shared().map_err(tables_unavailable)?;
    preview_with(session, library, id, tables)
}

/// [`preview`] against the given tables.
pub fn preview_with(
    session: &AppSession,
    library: &ProfileLibrary,
    id: &str,
    tables: &TableSet,
) -> Result<ProfilePreview, CommandError> {
    let profile = library.get(id)?;
    Ok(resolved(session, &profile, tables)?.1)
}

/// Result of applying a profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ProfileApplied {
    /// The change as one undo step, also sent as `project-patched`.
    pub patched: ProjectPatched,
    /// What the application changed and what it left out.
    pub preview: ProfilePreview,
    /// If the general tolerance changed and characteristics would follow it: the offer to
    /// update them (M3 decision 22). `null` otherwise.
    pub general_offer: Option<GeneralOffer>,
}

/// Applies the library profile `id` to the open project as one undo step (FR-SET-01).
pub fn apply(
    session: &mut AppSession,
    library: &ProfileLibrary,
    id: &str,
) -> Result<ProfileApplied, CommandError> {
    let tables = TableSet::shipped_shared().map_err(tables_unavailable)?;
    apply_with(session, library, id, tables)
}

/// [`apply`] against the given tables: a general tolerance they lack is left out and reported.
pub fn apply_with(
    session: &mut AppSession,
    library: &ProfileLibrary,
    id: &str,
    tables: &TableSet,
) -> Result<ProfileApplied, CommandError> {
    let profile = library.get(id)?;
    let (resolution, preview) = resolved(session, &profile, tables)?;
    let before = general_key(session)?;
    let patched = session.execute(Command::ApplyProfile {
        profile: Box::new(profile),
        general: resolution.general,
        general_geometric: resolution.general_geometric,
    })?;
    let general_offer = offer_since(session, &before)?;
    Ok(ProfileApplied {
        patched,
        preview,
        general_offer,
    })
}

/// The report the Report tab starts with for the profile of the open project: the first of its
/// templates that this build has (FR-SET-01). `null` without a profile or such a template.
pub fn report_of_project(session: &AppSession) -> Option<ReportDocument> {
    let profile = session.project()?.profile.as_ref()?;
    dimo_export::preselected_report(&profile.export.templates)
}

/// Result of importing a profile file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ProfileImport {
    /// The file dialog was cancelled.
    Cancelled,
    /// The profile is in the library.
    Imported {
        /// ID of the new entry.
        id: String,
        /// The library after the import.
        entries: Vec<ProfileEntry>,
    },
}

/// Result of exporting a profile file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum ProfileFileExport {
    /// The file dialog was cancelled.
    Cancelled,
    /// The file is written.
    Exported {
        /// Name of the written file, without its folder.
        file_name: String,
    },
}

/// The profiles of the library: valid ones by name, then the files that cannot be used, each
/// with its problem. A broken file never hides the others.
#[tauri::command]
#[specta::specta]
pub async fn profile_library(app: AppHandle) -> Result<Vec<ProfileEntry>, CommandError> {
    let library = library(&app);
    crate::ipc::blocking(move || Ok(entries(&library))).await
}

/// What the profile editor chooses from: the general tolerances this build resolves and the
/// report templates it has.
#[tauri::command]
#[specta::specta]
pub async fn profile_choices() -> Result<ProfileChoices, CommandError> {
    choices()
}

/// Stores `profile` in the library: a new entry for `id` `null`, else a replacement of that
/// entry (renaming its file when the name changed). A name another profile has is refused with
/// the reason `name_taken`, an invalid profile with `invalid_value`.
#[tauri::command]
#[specta::specta]
pub async fn save_profile(
    app: AppHandle,
    id: Option<String>,
    profile: Profile,
) -> Result<ProfileSaved, CommandError> {
    let library = library(&app);
    crate::ipc::blocking(move || save(&library, id.as_deref(), &profile)).await
}

/// Gives the library profile `id` another name. Returns the library; the ID changes with the
/// name.
#[tauri::command]
#[specta::specta]
pub async fn rename_profile(
    app: AppHandle,
    id: String,
    name: String,
) -> Result<ProfileSaved, CommandError> {
    let library = library(&app);
    crate::ipc::blocking(move || {
        let id = library.rename(&id, &name)?;
        Ok(ProfileSaved {
            id,
            entries: entries(&library),
            skipped: Vec::new(),
        })
    })
    .await
}

/// Removes a profile file from the library. Projects that were given the profile keep their
/// copy. Returns the library.
#[tauri::command]
#[specta::specta]
pub async fn delete_profile(app: AppHandle, id: String) -> Result<Vec<ProfileEntry>, CommandError> {
    let library = library(&app);
    crate::ipc::blocking(move || {
        library.delete(&id)?;
        Ok(entries(&library))
    })
    .await
}

/// Lets the user pick a profile file and adds it to the library (FR-SET-02). A file that is no
/// valid profile, or whose name a library profile has, is refused and nothing is added.
#[tauri::command]
#[specta::specta]
pub async fn import_profile(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<ProfileImport, CommandError> {
    let Some(path) = dialogs::pick_file(&window, FILTER, DevOverride::ImportProfile).await else {
        return Ok(ProfileImport::Cancelled);
    };
    let library = library(&app);
    crate::ipc::blocking(move || {
        let (id, _) = library.import(&path)?;
        Ok(ProfileImport::Imported {
            id,
            entries: entries(&library),
        })
    })
    .await
}

/// Lets the user choose where to write the library profile `id` as a file (FR-SET-02).
#[tauri::command]
#[specta::specta]
pub async fn export_profile(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
) -> Result<ProfileFileExport, CommandError> {
    let library = library(&app);
    let profile = {
        let (library, id) = (library.clone(), id.clone());
        crate::ipc::blocking(move || Ok(library.get(&id)?)).await?
    };
    let suggested = ProfileLibrary::export_file_name(&profile.profile.name);
    let Some(path) = dialogs::save_file(&window, FILTER, &suggested, DevOverride::ExportDir).await
    else {
        return Ok(ProfileFileExport::Cancelled);
    };
    crate::ipc::blocking(move || {
        library.export(&id, &path)?;
        Ok(ProfileFileExport::Exported {
            file_name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        })
    })
    .await
}

/// Saves the settings of the open project as a new library profile `name`: numbering, balloon
/// style, general tolerance and decimal rules, plus the markers and templates of the project's
/// profile. `report` is the report chosen on the Report tab, used as the template when the
/// project has none.
#[tauri::command]
#[specta::specta]
pub async fn save_project_as_profile(
    app: AppHandle,
    name: String,
    report: ReportDocument,
) -> Result<ProfileSaved, CommandError> {
    let library = library(&app);
    with_session(app, move |_, session| {
        save_from_project(session, &library, &name, report)
    })
    .await
}

/// What applying the library profile `id` to the open project would change and leave out,
/// for the summary before the user confirms. Changes nothing.
#[tauri::command]
#[specta::specta]
pub async fn preview_profile(app: AppHandle, id: String) -> Result<ProfilePreview, CommandError> {
    let library = library(&app);
    with_session(app, move |_, session| preview(session, &library, &id)).await
}

/// Applies the library profile `id` to the open project as one undo step and keeps a copy of it
/// in the project. Parts the tables of this build or a locked numbering do not allow are left
/// out and listed in the answer.
#[tauri::command]
#[specta::specta]
pub async fn apply_profile(app: AppHandle, id: String) -> Result<ProfileApplied, CommandError> {
    let library = library(&app);
    with_session(app, move |app, session| {
        let mut applied = apply(session, &library, &id)?;
        applied.patched = emit_patched(app, applied.patched);
        Ok(applied)
    })
    .await
}

/// The report the profile of the open project preselects on the Report tab, `null` if there is
/// none.
#[tauri::command]
#[specta::specta]
pub async fn profile_report(app: AppHandle) -> Result<Option<ReportDocument>, CommandError> {
    with_session(app, |_, session| Ok(report_of_project(session))).await
}
