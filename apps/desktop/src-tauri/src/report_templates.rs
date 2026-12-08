//! Report templates of the user (A.22, FR-EXP-07, FR-EXP-08): the list of bundled and installed
//! template sets, import and export of template packs, removing a set, and the report a
//! customer profile asks for.
//!
//! The rules live in the crates: [`dimo_report::library`] (the template folder),
//! [`dimo_report::pack`] (pack files), [`dimo_report::TemplateSet`] (what a usable set is) and
//! [`dimo_export`] (`profile_report`). This module shows the file dialogs and answers the
//! webview. The webview names templates by id and folders by name, never by path (NFR-SEC-01);
//! the only path it hears is the template folder, which it shows as text.
//!
//! **Fallback.** A template that is named but not installed (the remembered choice of the
//! user, or an entry of a customer profile) never stops a report: the bundled set is used and
//! [`ReportTemplates::missing`] names the template, so the Report tab can say so. The preview,
//! Print and every export resolve a choice through [`resolve`], so they print the same file.

use std::path::PathBuf;

use dimo_report::library::{LibraryEntry, TemplateLibrary};
use dimo_report::pack::{PACK_EXTENSION, write_pack};
use dimo_report::{ReportDocument, TemplateProblem, TemplateReason, TemplateSet, bundled_ids};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::dialogs::{self, DevOverride, Filter};
use crate::ipc::CommandError;
use crate::project::with_session;

/// Folder of the user's report templates in the app config directory.
pub const TEMPLATES_FOLDER: &str = "report-templates";

/// A pack file is read up to this size.
const MAX_PACK_FILE: u64 = 40 * 1024 * 1024;

const FILTER: Filter = Filter {
    name: "Template pack",
    extensions: &[PACK_EXTENSION],
};

/// The template folder of the running app.
#[derive(Debug)]
pub struct TemplateState {
    library: TemplateLibrary,
}

impl TemplateState {
    /// The library in `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            library: TemplateLibrary::new(dir),
        }
    }
}

fn library(app: &AppHandle) -> TemplateLibrary {
    app.state::<TemplateState>().library.clone()
}

/// Why a template folder cannot be used, for the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct TemplateIssue {
    /// Why, for the translated text.
    pub reason: TemplateReason,
    /// What is wrong, in English, naming the file or key: for the "Details" line.
    pub message: String,
}

impl From<&TemplateProblem> for TemplateIssue {
    fn from(problem: &TemplateProblem) -> Self {
        Self {
            reason: problem.reason,
            message: problem.detail.clone(),
        }
    }
}

/// One report template set in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ReportTemplateEntry {
    /// Id of the set, `null` if its folder cannot be used. The bundled set has the id
    /// `dimo-default`.
    pub id: Option<String>,
    /// Name of the folder in the template folder, `null` for the bundled set. Names the entry
    /// for removal.
    pub folder: Option<String>,
    /// True for the set that comes with the app.
    pub bundled: bool,
    /// Version from the manifest.
    pub version: Option<u32>,
    /// The reports the set provides, in manifest order.
    pub documents: Vec<ReportDocument>,
    /// True if the set has a label file, which the spreadsheet reports need.
    pub spreadsheet: bool,
    /// Why the folder cannot be used, `null` for a usable set.
    pub problem: Option<TemplateIssue>,
}

fn documents_of(set: &TemplateSet) -> Vec<ReportDocument> {
    set.documents()
        .iter()
        .filter_map(|d| dimo_export::report_of_template(&d.name))
        .collect()
}

fn entry_of_set(set: &TemplateSet, folder: Option<String>, bundled: bool) -> ReportTemplateEntry {
    ReportTemplateEntry {
        id: Some(set.id().to_owned()),
        folder,
        bundled,
        version: Some(set.version()),
        documents: documents_of(set),
        spreadsheet: set.labels_file().is_some(),
        problem: None,
    }
}

impl From<LibraryEntry> for ReportTemplateEntry {
    fn from(entry: LibraryEntry) -> Self {
        match entry.set {
            Ok(set) => entry_of_set(&set, Some(entry.folder), false),
            Err(problem) => Self {
                id: None,
                folder: Some(entry.folder),
                bundled: false,
                version: None,
                documents: Vec::new(),
                spreadsheet: false,
                problem: Some((&problem).into()),
            },
        }
    }
}

/// The templates the Report tab chooses from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ReportTemplates {
    /// The bundled set first, then the sets of the template folder by name, then the folders
    /// that cannot be used.
    pub entries: Vec<ReportTemplateEntry>,
    /// The template folder, shown as text so the user can find it.
    pub folder: String,
    /// The id of the set in use: the one asked for if it is installed, else `null` (the bundled
    /// set).
    pub selected: Option<String>,
    /// The set that was asked for but is not installed; the bundled set is in use instead and
    /// the Report tab says so.
    pub missing: Option<String>,
}

/// The bundled sets, then the library.
fn entries(library: &TemplateLibrary) -> Vec<ReportTemplateEntry> {
    let mut list: Vec<ReportTemplateEntry> = bundled_ids()
        .filter_map(|id| TemplateSet::bundled(id).ok())
        .map(|set| entry_of_set(&set, None, true))
        .collect();
    list.extend(library.list().into_iter().map(Into::into));
    list
}

/// What `requested` stands for among `entries`: the id of an installed user set, `None` for
/// the bundled set, and the id that is not installed.
pub fn select(
    entries: &[ReportTemplateEntry],
    requested: Option<&str>,
) -> (Option<String>, Option<String>) {
    let Some(requested) = requested else {
        return (None, None);
    };
    match entries
        .iter()
        .find(|e| e.id.as_deref() == Some(requested) && e.problem.is_none())
    {
        Some(entry) if entry.bundled => (None, None),
        Some(_) => (Some(requested.to_owned()), None),
        None => (None, Some(requested.to_owned())),
    }
}

/// The templates and what `requested` (the remembered choice, `null` for the bundled set)
/// stands for.
pub fn templates(library: &TemplateLibrary, requested: Option<&str>) -> ReportTemplates {
    let entries = entries(library);
    let (selected, missing) = select(&entries, requested);
    ReportTemplates {
        entries,
        folder: library.dir().display().to_string(),
        selected,
        missing,
    }
}

/// The template set to render with for `requested`: the installed set of that id, or `None`
/// (the bundled set) for no choice and for a set that is not installed or cannot be used. The
/// fallback is not an error; [`templates`] reports it for the notice.
pub fn resolve(library: &TemplateLibrary, requested: Option<&str>) -> Option<TemplateSet> {
    let id = requested?;
    let found = library.find(id);
    if found.is_none() && !bundled_ids().any(|b| b == id) {
        tracing::info!("report template {id} is not installed, using the bundled one");
    }
    found
}

/// [`resolve`] for a command: loads the template folder off the async runtime.
pub async fn resolve_in(
    app: &AppHandle,
    requested: Option<String>,
) -> Result<Option<TemplateSet>, CommandError> {
    let library = library(app);
    crate::ipc::blocking(move || Ok(resolve(&library, requested.as_deref()))).await
}

/// The bundled and installed report templates, with the one the remembered choice `requested`
/// stands for. A broken folder is listed with its problem and never hides the others.
#[tauri::command]
#[specta::specta]
pub async fn report_templates(
    app: AppHandle,
    requested: Option<String>,
) -> Result<ReportTemplates, CommandError> {
    let library = library(&app);
    crate::ipc::blocking(move || Ok(templates(&library, requested.as_deref()))).await
}

/// A set of a pack that was not installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct SkippedTemplate {
    /// Id of the set if its manifest could be read, else the folder in the pack.
    pub name: String,
    /// Why not.
    pub problem: TemplateIssue,
}

/// Result of importing a pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum TemplatesImport {
    /// The file dialog was cancelled.
    Cancelled,
    /// The pack was read. Some sets may have been left out.
    Imported {
        /// Ids of the installed sets.
        imported: Vec<String>,
        /// The sets that were left out, each with its reason.
        skipped: Vec<SkippedTemplate>,
    },
}

/// Installs the usable sets of the pack file at `path`.
pub fn import_pack(
    library: &TemplateLibrary,
    path: &std::path::Path,
) -> Result<TemplatesImport, CommandError> {
    let meta = std::fs::metadata(path).map_err(|e| CommandError::io(path, &e))?;
    if meta.len() > MAX_PACK_FILE {
        return Err(TemplateProblem::new(
            TemplateReason::TooLarge,
            format!(
                "{} is larger than {} MiB",
                path.display(),
                MAX_PACK_FILE >> 20
            ),
        )
        .into());
    }
    let bytes = std::fs::read(path).map_err(|e| CommandError::io(path, &e))?;
    let report = library.import(&bytes)?;
    Ok(TemplatesImport::Imported {
        imported: report.imported,
        skipped: report
            .skipped
            .into_iter()
            .map(|skipped| SkippedTemplate {
                name: skipped.id.unwrap_or(skipped.folder),
                problem: (&skipped.problem).into(),
            })
            .collect(),
    })
}

/// Lets the user pick a template pack and installs its sets (FR-EXP-08). A set that is not
/// usable, or whose id is installed already, is left out and listed with its reason; the others
/// are installed. A file that is no pack is refused.
#[tauri::command]
#[specta::specta]
pub async fn import_report_templates(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<TemplatesImport, CommandError> {
    let Some(path) = dialogs::pick_file(&window, FILTER, DevOverride::ImportTemplates).await else {
        return Ok(TemplatesImport::Cancelled);
    };
    let library = library(&app);
    crate::ipc::blocking(move || import_pack(&library, &path)).await
}

/// Result of exporting a pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum TemplatesExport {
    /// The file dialog was cancelled.
    Cancelled,
    /// The pack is written.
    Exported {
        /// Name of the written file, without its folder.
        file_name: String,
    },
}

/// The pack of the set `id`, bundled or installed.
pub fn pack_of(library: &TemplateLibrary, id: &str) -> Result<Vec<u8>, CommandError> {
    let set = if bundled_ids().any(|bundled| bundled == id) {
        TemplateSet::bundled(id)?
    } else {
        library.find(id).ok_or_else(|| {
            TemplateProblem::new(
                TemplateReason::FileMissing,
                format!("no installed template with the id {id}"),
            )
        })?
    };
    Ok(write_pack(&[&set])?)
}

/// Lets the user choose where to write the set `id` as a pack file (FR-EXP-08). The bundled
/// set can be exported too, as the starting point of an own template: change its id before
/// the pack is imported again.
#[tauri::command]
#[specta::specta]
pub async fn export_report_template(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
) -> Result<TemplatesExport, CommandError> {
    let library = library(&app);
    let bytes = {
        let (library, id) = (library, id.clone());
        crate::ipc::blocking(move || pack_of(&library, &id)).await?
    };
    let suggested = format!("{id}.{PACK_EXTENSION}");
    let Some(path) = dialogs::save_file(&window, FILTER, &suggested, DevOverride::ExportDir).await
    else {
        return Ok(TemplatesExport::Cancelled);
    };
    crate::ipc::blocking(move || {
        crate::export::write_file(&path, &bytes)?;
        Ok(TemplatesExport::Exported {
            file_name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        })
    })
    .await
}

/// Deletes the template folder `folder` with everything in it. The webview asks the user
/// first. A folder name that is not a plain name of the template folder is refused.
#[tauri::command]
#[specta::specta]
pub async fn remove_report_template(app: AppHandle, folder: String) -> Result<(), CommandError> {
    let library = library(&app);
    crate::ipc::blocking(move || Ok(library.remove(&folder)?)).await
}

/// The report a customer profile of the open project asks for (FR-SET-01, FR-EXP-07).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ProfileTemplate {
    /// The installed set to use, `null` for the bundled set.
    pub template: Option<String>,
    /// The report to select.
    pub document: ReportDocument,
    /// The set the profile names that is not installed; the bundled set is used instead.
    pub missing: Option<String>,
}

/// The report the profile of the project asks for, with user templates of `library`.
pub fn profile_template(
    library: &TemplateLibrary,
    templates: &[String],
) -> Option<ProfileTemplate> {
    let installed: Vec<String> = library
        .list()
        .into_iter()
        .filter_map(|e| e.set.ok())
        .map(|set| set.id().to_owned())
        .collect();
    dimo_export::profile_report(templates, &installed).map(|r| ProfileTemplate {
        template: r.template,
        document: r.document,
        missing: r.missing,
    })
}

/// The template and report the profile of the open project asks for: the first entry of its
/// template list that names a report this build knows, a user template as `<id>/<report>`.
/// A user template that is not installed is not an error: the bundled set is chosen for the
/// report and `missing` names the template for the notice. `null` without a profile or such an
/// entry.
#[tauri::command]
#[specta::specta]
pub async fn profile_report_template(
    app: AppHandle,
) -> Result<Option<ProfileTemplate>, CommandError> {
    let wanted = with_session(app.clone(), |_, session| {
        Ok(session
            .project()
            .and_then(|p| p.profile.as_ref())
            .map(|profile| profile.export.templates.clone()))
    })
    .await?;
    let Some(wanted) = wanted else {
        return Ok(None);
    };
    let library = library(&app);
    crate::ipc::blocking(move || Ok(profile_template(&library, &wanted))).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use dimo_report::pack::read_pack;

    use super::*;

    fn acme() -> TemplateSet {
        let doc = "[[documents]]\nname = \"inspection-report\"\nmain = \"main.typ\"\n";
        TemplateSet::from_user_files([
            (
                "template.toml".to_owned(),
                format!("id = \"acme-forms\"\nversion = 2\nlabels = \"labels.toml\"\n{doc}")
                    .into_bytes(),
            ),
            ("main.typ".to_owned(), b"= Hi".to_vec()),
            (
                "labels.toml".to_owned(),
                b"[en]\na = \"x\"\n[de]\na = \"y\"\n".to_vec(),
            ),
        ])
        .unwrap()
    }

    fn library() -> (tempfile::TempDir, TemplateLibrary) {
        let dir = tempfile::tempdir().unwrap();
        let library = TemplateLibrary::new(dir.path().join(TEMPLATES_FOLDER));
        (dir, library)
    }

    /// Table driven: what the remembered choice stands for (FR-EXP-07 fallback).
    #[test]
    fn a_missing_template_falls_back_to_the_bundled_one() {
        let (_dir, library) = library();
        library.install(&acme()).unwrap();
        // A broken folder is listed but cannot be chosen.
        std::fs::create_dir_all(library.dir().join("broken")).unwrap();
        let cases: [(Option<&str>, Option<&str>, Option<&str>); 6] = [
            (None, None, None),
            (Some("dimo-default"), None, None),
            (Some("acme-forms"), Some("acme-forms"), None),
            (Some("gone"), None, Some("gone")),
            (Some("broken"), None, Some("broken")),
            (Some(""), None, Some("")),
        ];
        for (requested, selected, missing) in cases {
            let found = templates(&library, requested);
            assert_eq!(
                (found.selected.as_deref(), found.missing.as_deref()),
                (selected, missing),
                "{requested:?}"
            );
            // Rendering falls back the same way.
            assert_eq!(resolve(&library, requested).is_some(), selected.is_some());
        }
    }

    #[test]
    fn the_list_has_the_bundled_set_then_the_folders_with_their_problems() {
        let (_dir, library) = library();
        assert_eq!(templates(&library, None).entries.len(), 1);
        library.install(&acme()).unwrap();
        std::fs::create_dir_all(library.dir().join("empty")).unwrap();
        let list = templates(&library, None);
        let summary: Vec<_> = list
            .entries
            .iter()
            .map(|e| {
                (
                    e.id.as_deref(),
                    e.bundled,
                    e.documents.len(),
                    e.problem.as_ref().map(|p| p.reason),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (Some("dimo-default"), true, 4, None),
                (Some("acme-forms"), false, 1, None),
                (None, false, 0, Some(TemplateReason::ManifestMissing)),
            ]
        );
        assert!(list.entries[1].spreadsheet);
        assert!(list.folder.ends_with(TEMPLATES_FOLDER));
    }

    #[test]
    fn packs_are_imported_and_exported_through_files() {
        let (dir, library) = library();
        let pack = write_pack(&[&acme(), &TemplateSet::bundled("dimo-default").unwrap()]).unwrap();
        let path = dir.path().join("two.dimopack");
        std::fs::write(&path, &pack).unwrap();
        let TemplatesImport::Imported { imported, skipped } = import_pack(&library, &path).unwrap()
        else {
            panic!("not imported");
        };
        assert_eq!(imported, ["acme-forms"]);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].name, "dimo-default");
        assert_eq!(skipped[0].problem.reason, TemplateReason::IdReserved);
        // Importing again skips the set that is installed.
        let TemplatesImport::Imported { imported, skipped } = import_pack(&library, &path).unwrap()
        else {
            panic!("not imported");
        };
        assert_eq!(imported, Vec::<String>::new());
        assert_eq!(skipped[0].problem.reason, TemplateReason::IdTaken);
        // A file that is no pack, and a missing file.
        std::fs::write(dir.path().join("x.dimopack"), b"nonsense").unwrap();
        assert!(matches!(
            import_pack(&library, &dir.path().join("x.dimopack")),
            Err(CommandError::Export {
                reason: crate::ipc::ExportReason::TemplatePackInvalid,
                ..
            })
        ));
        assert!(matches!(
            import_pack(&library, &dir.path().join("nope.dimopack")),
            Err(CommandError::Io { .. })
        ));
        // Export: installed and bundled sets; an unknown id is refused.
        let exported = pack_of(&library, "acme-forms").unwrap();
        assert_eq!(read_pack(&exported).unwrap().len(), 1);
        assert_eq!(
            read_pack(&pack_of(&library, "dimo-default").unwrap())
                .unwrap()
                .len(),
            1
        );
        assert!(pack_of(&library, "gone").is_err());
    }

    #[test]
    fn profiles_name_user_templates_and_fall_back() {
        let (_dir, library) = library();
        library.install(&acme()).unwrap();
        let list = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let found = profile_template(&library, &list(&["acme-forms/inspection-report"])).unwrap();
        assert_eq!(found.template.as_deref(), Some("acme-forms"));
        assert_eq!(found.document, ReportDocument::InspectionReport);
        assert_eq!(found.missing, None);
        let found = profile_template(&library, &list(&["gone/first-article"])).unwrap();
        assert_eq!(found.template, None);
        assert_eq!(found.document, ReportDocument::FirstArticle);
        assert_eq!(found.missing.as_deref(), Some("gone"));
        assert_eq!(profile_template(&library, &list(&["x/y"])), None);
    }
}
