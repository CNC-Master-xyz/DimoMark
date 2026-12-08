//! Report template sets (FR-EXP-06, M3 decision 10).
//!
//! A template set is a folder with a `template.toml` manifest and Typst files. The bundled set
//! `dimo-default` lives in `data/templates/dimo-default/` and is embedded at compile time, so
//! rendering never reads the file system (NFR-SEC-05).
//!
//! A user template set (FR-EXP-07, FR-EXP-08) has the same layout and is held in memory like
//! the bundled one, read from a folder or a pack by [`crate::library`] and [`crate::pack`].
//! [`TemplateSet::from_user_files`] adds the checks a set from outside needs: an id that can
//! name a folder, no clash with a bundled id, only documents the app knows, label texts in both
//! languages and size limits. Every refusal is a [`TemplateProblem`] with a [`TemplateReason`]
//! the app translates.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ReportDocument, ReportError};

/// Name of the manifest file inside a template set.
pub const MANIFEST: &str = "template.toml";

/// Path of the data file the renderer adds next to the template files. Templates read it with
/// `json("/data.json")`; a template set must not contain a file with this name.
pub const DATA_FILE: &str = "data.json";

/// Files of the bundled `dimo-default` set, embedded at compile time. Every file of the folder
/// must be listed here (checked by a test).
const DIMO_DEFAULT: EmbeddedFiles = &[
    (
        MANIFEST,
        include_bytes!("../../../data/templates/dimo-default/template.toml"),
    ),
    (
        "check-sheet.typ",
        include_bytes!("../../../data/templates/dimo-default/check-sheet.typ"),
    ),
    (
        "common.typ",
        include_bytes!("../../../data/templates/dimo-default/common.typ"),
    ),
    (
        "inspection-report.typ",
        include_bytes!("../../../data/templates/dimo-default/inspection-report.typ"),
    ),
    (
        "labels.toml",
        include_bytes!("../../../data/templates/dimo-default/labels.toml"),
    ),
    (
        "first-article.typ",
        include_bytes!("../../../data/templates/dimo-default/first-article.typ"),
    ),
    (
        "forms.typ",
        include_bytes!("../../../data/templates/dimo-default/forms.typ"),
    ),
    (
        "initial-sample.typ",
        include_bytes!("../../../data/templates/dimo-default/initial-sample.typ"),
    ),
];

/// Files of a template set compiled into the binary: `(relative path, content)`.
type EmbeddedFiles = &'static [(&'static str, &'static [u8])];

/// Bundled template sets by id.
const BUNDLED: &[(&str, EmbeddedFiles)] = &[("dimo-default", DIMO_DEFAULT)];

/// Ids of the template sets compiled into the binary.
pub fn bundled_ids() -> impl Iterator<Item = &'static str> {
    BUNDLED.iter().map(|(id, _)| *id)
}

/// Longest template id, in bytes.
pub const MAX_ID_LEN: usize = 64;
/// Most files in a user template set.
pub const MAX_FILES: usize = 128;
/// Largest single file of a user template set, in bytes.
pub const MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
/// Largest user template set in total, in bytes.
pub const MAX_SET_BYTES: usize = 16 * 1024 * 1024;

/// Why a user template set, folder or pack cannot be used. The app translates these; the
/// `detail` of a [`TemplateProblem`] is English text for the "Details" line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TemplateReason {
    /// The folder has no `template.toml`.
    ManifestMissing,
    /// `template.toml` is not valid TOML, has an unknown key or a missing one.
    ManifestInvalid,
    /// The id is empty, too long or has characters other than `a-z 0-9 . _ -`.
    IdInvalid,
    /// The id is the id of a bundled set.
    IdReserved,
    /// Another installed set has this id.
    IdTaken,
    /// The manifest lists no document.
    NoDocuments,
    /// A document has a name the app does not know.
    DocumentUnknown,
    /// Two documents have the same name.
    DocumentDuplicate,
    /// A document or the label file names a file the set does not have.
    FileMissing,
    /// A file path is not allowed (outside the set, reserved name, odd characters).
    PathInvalid,
    /// The label file is not TOML or lacks the `en` or `de` table.
    LabelsInvalid,
    /// The set has too many files or a file or the whole set is too large.
    TooLarge,
    /// A file or folder could not be read or written.
    Unreadable,
    /// The pack is not a ZIP archive, or has an entry that is not allowed.
    PackInvalid,
    /// The pack holds no template set.
    PackEmpty,
}

/// A user template set cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{detail}")]
pub struct TemplateProblem {
    /// The reason, for the translated text.
    pub reason: TemplateReason,
    /// What is wrong, in English, naming the file or key.
    pub detail: String,
}

impl TemplateProblem {
    /// A problem with this reason and detail.
    pub fn new(reason: TemplateReason, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: detail.into(),
        }
    }
}

impl From<TemplateProblem> for ReportError {
    fn from(problem: TemplateProblem) -> Self {
        Self::InvalidTemplate(problem.detail)
    }
}

fn problem(reason: TemplateReason, detail: impl Into<String>) -> TemplateProblem {
    TemplateProblem::new(reason, detail)
}

/// True if `id` can be the id of a user template set: 1 to [`MAX_ID_LEN`] characters of
/// `a-z 0-9 . _ -`, starting with a letter or digit and not ending in a dot. The id names the
/// folder of the set.
pub fn valid_id(id: &str) -> bool {
    id.chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id.len() <= MAX_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
        && !id.ends_with('.')
        && !is_device_name(id)
}

/// True if `name` is a reserved device name of Windows (`con`, `nul`, `com1`, ...), alone or
/// before a dot: a folder of that name cannot be created there.
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    matches!(stem, "con" | "prn" | "aux" | "nul")
        || ((stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.len() == 4
            && stem.ends_with(|c: char| c.is_ascii_digit() && c != '0'))
}

/// One document of a template set, for example the check sheet.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentSpec {
    /// Name used to select the document when rendering.
    pub name: String,
    /// Typst file of the set that is compiled for this document.
    pub main: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    id: String,
    version: u32,
    #[serde(default)]
    labels: Option<String>,
    documents: Vec<DocumentSpec>,
}

/// A validated template set held in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateSet {
    id: String,
    version: u32,
    labels: Option<String>,
    documents: Vec<DocumentSpec>,
    files: BTreeMap<String, Vec<u8>>,
}

impl TemplateSet {
    /// The bundled template set with this id.
    pub fn bundled(id: &str) -> Result<Self, ReportError> {
        let (_, files) = BUNDLED
            .iter()
            .find(|(bundled, _)| *bundled == id)
            .ok_or_else(|| ReportError::UnknownTemplate(id.to_string()))?;
        Self::from_files(
            files
                .iter()
                .map(|(path, bytes)| ((*path).to_string(), bytes.to_vec())),
        )
    }

    /// Builds a template set from `(relative path, content)` pairs. Paths use `/` and stay
    /// inside the set (no leading `/`, no `.` or `..` segments). One of them must be the
    /// manifest `template.toml`.
    pub fn from_files(
        files: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Result<Self, ReportError> {
        Ok(Self::parse(files)?)
    }

    /// [`from_files`](Self::from_files) with a [`TemplateProblem`] as the error.
    pub fn parse(
        files: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Result<Self, TemplateProblem> {
        let mut map = BTreeMap::new();
        for (path, bytes) in files {
            check_path(&path)?;
            if path == DATA_FILE {
                return Err(problem(
                    TemplateReason::PathInvalid,
                    format!("the file name {DATA_FILE} is reserved for the report data"),
                ));
            }
            map.insert(path, bytes);
        }
        let manifest = map.get(MANIFEST).ok_or_else(|| {
            problem(
                TemplateReason::ManifestMissing,
                format!("{MANIFEST} is missing"),
            )
        })?;
        let manifest = std::str::from_utf8(manifest).map_err(|_| {
            problem(
                TemplateReason::ManifestInvalid,
                format!("{MANIFEST} is not UTF-8"),
            )
        })?;
        let manifest: Manifest = toml::from_str(manifest).map_err(|err| {
            problem(
                TemplateReason::ManifestInvalid,
                format!("{MANIFEST}: {err}"),
            )
        })?;
        if manifest.id.trim().is_empty() {
            return Err(problem(TemplateReason::IdInvalid, "empty template id"));
        }
        for document in &manifest.documents {
            if !map.contains_key(&document.main) {
                return Err(problem(
                    TemplateReason::FileMissing,
                    format!(
                        "document {} names the missing file {}",
                        document.name, document.main
                    ),
                ));
            }
        }
        if let Some(labels) = &manifest.labels
            && !map.contains_key(labels)
        {
            return Err(problem(
                TemplateReason::FileMissing,
                format!("labels names the missing file {labels}"),
            ));
        }
        Ok(Self {
            id: manifest.id,
            version: manifest.version,
            labels: manifest.labels,
            documents: manifest.documents,
            files: map,
        })
    }

    /// A template set from outside the app (a folder of the user, a pack): limits on files and
    /// sizes, then [`parse`](Self::parse), then the rules of a user set:
    ///
    /// - the id passes [`valid_id`] and is not the id of a bundled set;
    /// - the version is at least 1;
    /// - there is at least one document, each with a name of [`ReportDocument`], none twice;
    /// - the label file, if there is one, is TOML with an `en` and a `de` table.
    ///
    /// Typst errors are not found here: they show when a document is rendered, with file and
    /// line.
    pub fn from_user_files(
        files: impl IntoIterator<Item = (String, Vec<u8>)>,
    ) -> Result<Self, TemplateProblem> {
        let files: Vec<(String, Vec<u8>)> = files.into_iter().collect();
        check_limits(
            files
                .iter()
                .map(|(path, bytes)| (path.as_str(), bytes.len())),
        )?;
        let set = Self::parse(files)?;
        set.check_user_rules()?;
        Ok(set)
    }

    fn check_user_rules(&self) -> Result<(), TemplateProblem> {
        if !valid_id(&self.id) {
            return Err(problem(
                TemplateReason::IdInvalid,
                format!(
                    "the id {:?} must be 1 to {MAX_ID_LEN} characters of a-z, 0-9, dot, underscore or hyphen",
                    self.id
                ),
            ));
        }
        if bundled_ids().any(|bundled| bundled == self.id) {
            return Err(problem(
                TemplateReason::IdReserved,
                format!("the id {} belongs to a bundled template", self.id),
            ));
        }
        if self.version == 0 {
            return Err(problem(
                TemplateReason::ManifestInvalid,
                "the version must be at least 1",
            ));
        }
        if self.documents.is_empty() {
            return Err(problem(
                TemplateReason::NoDocuments,
                "the manifest lists no document",
            ));
        }
        for (index, document) in self.documents.iter().enumerate() {
            if !ReportDocument::ALL
                .iter()
                .any(|known| known.name() == document.name)
            {
                let known: Vec<&str> = ReportDocument::ALL.iter().map(|d| d.name()).collect();
                return Err(problem(
                    TemplateReason::DocumentUnknown,
                    format!(
                        "document {:?} is not one of {}",
                        document.name,
                        known.join(", ")
                    ),
                ));
            }
            if self.documents[..index]
                .iter()
                .any(|d| d.name == document.name)
            {
                return Err(problem(
                    TemplateReason::DocumentDuplicate,
                    format!("document {} is listed twice", document.name),
                ));
            }
        }
        if let Some(path) = &self.labels {
            let labels_problem = |detail: String| problem(TemplateReason::LabelsInvalid, detail);
            let text = self
                .files
                .get(path)
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .ok_or_else(|| labels_problem(format!("{path} is not UTF-8 text")))?;
            let table: toml::Table =
                toml::from_str(text).map_err(|err| labels_problem(format!("{path}: {err}")))?;
            for language in ["en", "de"] {
                if !matches!(table.get(language), Some(toml::Value::Table(_))) {
                    return Err(labels_problem(format!("{path} has no [{language}] table")));
                }
            }
        }
        Ok(())
    }

    /// Template id from the manifest.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Template version from the manifest.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// Path of the label file (TOML with one table per language), if the manifest names one.
    pub fn labels_file(&self) -> Option<&str> {
        self.labels.as_deref()
    }

    /// Documents in manifest order.
    pub fn documents(&self) -> &[DocumentSpec] {
        &self.documents
    }

    /// The document with this name.
    pub fn document(&self, name: &str) -> Result<&DocumentSpec, ReportError> {
        self.documents
            .iter()
            .find(|d| d.name == name)
            .ok_or_else(|| ReportError::UnknownDocument {
                template: self.id.clone(),
                document: name.to_string(),
            })
    }

    /// All files of the set, by relative path.
    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }
}

/// True if `path` is a relative path of a template file: `/` separated, no empty, `.` or `..`
/// segment, no backslash.
pub(crate) fn safe_path(path: &str) -> bool {
    !(path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == ".."))
}

fn check_path(path: &str) -> Result<(), TemplateProblem> {
    if !safe_path(path) {
        return Err(TemplateProblem::new(
            TemplateReason::PathInvalid,
            format!("invalid file path in template: {path:?}"),
        ));
    }
    Ok(())
}

/// The limits of a user set: file count, size of a file and of the whole set.
pub(crate) fn check_limits<'a>(
    files: impl Iterator<Item = (&'a str, usize)>,
) -> Result<(), TemplateProblem> {
    let (mut count, mut total) = (0usize, 0usize);
    for (path, len) in files {
        count += 1;
        total = total.saturating_add(len);
        if len > MAX_FILE_BYTES {
            return Err(TemplateProblem::new(
                TemplateReason::TooLarge,
                format!("{path} is larger than {} MiB", MAX_FILE_BYTES >> 20),
            ));
        }
    }
    if count > MAX_FILES || total > MAX_SET_BYTES {
        return Err(TemplateProblem::new(
            TemplateReason::TooLarge,
            format!(
                "a template set has at most {MAX_FILES} files and {} MiB",
                MAX_SET_BYTES >> 20
            ),
        ));
    }
    Ok(())
}
