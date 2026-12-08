//! OCR in the app (A.30, experimental; FR-REC-04, FR-SET-03, ADR 0012).
//!
//! OCR reads sheets without PDF text (scans, photos, text as curves) during auto detect. It is
//! used only if all of these hold:
//!
//! - the app was built with the cargo feature `ocr` ([`BUILT`]); the default build has none;
//! - the organization policy file does not forbid it: `{"ocr": false}` in the same file that
//!   can hide the update check ([`crate::update::policy_path`]);
//! - the user turned it on in File > Options ([`crate::settings::AppSettings::ocr`]);
//! - the OCR folder holds the model files with the checksums of the manifest and the ONNX
//!   Runtime library ([`OcrAvailability`]).
//!
//! The OCR folder is `ocr` in the app config directory, or the folder named by
//! `DIMO_OCR_MODELS`; the runtime library is in it, or where `DIMO_ORT_LIBRARY` says. Nothing
//! is downloaded. The engine is loaded once, at the first detection that needs it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dimo_vision::OcrEngine;
use dimo_vision::models::{MODELS_ENV, Manifest, RUNTIME_ENV, runtime_file_name};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Whether this build has the OCR engine (cargo feature `ocr`).
pub const BUILT: bool = cfg!(feature = "ocr");

/// Key of the policy file that forbids OCR.
pub const POLICY_KEY: &str = "ocr";

/// Name of the OCR folder in the app config directory.
pub const OCR_FOLDER: &str = "ocr";

/// What File > Options shows about OCR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct OcrAvailability {
    /// The build has the OCR engine. Without it the switch is hidden.
    pub built: bool,
    /// The organization policy file allows OCR. If not, the switch is hidden.
    pub allowed: bool,
    /// The folder the model files and the runtime library go into; empty if unknown.
    pub folder: String,
    /// Files the folder lacks, by name. Empty when all are there (their checksums are checked
    /// when the engine loads).
    pub missing: Vec<String>,
}

/// The OCR folder: `DIMO_OCR_MODELS`, else `ocr` in `config_dir`.
pub fn ocr_folder(config_dir: Option<&Path>) -> Option<PathBuf> {
    std::env::var_os(MODELS_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| config_dir.map(|d| d.join(OCR_FOLDER)))
}

/// The runtime library: `DIMO_ORT_LIBRARY`, else the library file in `folder`.
pub fn runtime_library(folder: &Path) -> PathBuf {
    std::env::var_os(RUNTIME_ENV)
        .filter(|v| !v.is_empty())
        .map_or_else(|| folder.join(runtime_file_name()), PathBuf::from)
}

/// Whether the system policy file allows OCR.
pub fn policy_allows() -> bool {
    crate::update::policy_allows_key(crate::update::policy_path(), POLICY_KEY)
}

/// The files `folder` lacks: the model files of the manifest and the runtime library.
pub fn missing_files(folder: &Path) -> Vec<String> {
    let mut files: Vec<String> = Manifest::shipped()
        .map(|m| {
            [
                m.models.detection,
                m.models.recognition,
                m.models.dictionary,
            ]
            .into_iter()
            .map(|f| f.file)
            .collect()
        })
        .unwrap_or_default();
    let runtime = runtime_library(folder);
    let mut missing: Vec<String> = files
        .drain(..)
        .filter(|f| !folder.join(f).is_file())
        .collect();
    if !runtime.is_file() {
        missing.push(
            runtime
                .file_name()
                .map_or_else(runtime_file_name, |n| n.to_string_lossy().into_owned()),
        );
    }
    missing
}

/// What File > Options shows, for the config directory `config_dir`. Reads the policy file and
/// looks for files; loads nothing.
pub fn availability(config_dir: Option<&Path>) -> OcrAvailability {
    let folder = ocr_folder(config_dir);
    OcrAvailability {
        built: BUILT,
        allowed: policy_allows(),
        missing: folder.as_deref().map(missing_files).unwrap_or_default(),
        folder: folder.map(|f| f.display().to_string()).unwrap_or_default(),
    }
}

/// The loaded engine of the app, shared by all detection jobs.
#[derive(Debug, Default)]
pub struct OcrState {
    engine: std::sync::Mutex<Option<Arc<dyn OcrEngine>>>,
}

impl OcrState {
    /// The engine if OCR may be used and loads (see the module docs); `None` otherwise. A load
    /// error is logged and tried again at the next call, except a runtime library that did not
    /// load: the runtime is loaded once per process, so that needs a restart (ADR 0012).
    pub fn engine(&self, enabled: bool, config_dir: Option<&Path>) -> Option<Arc<dyn OcrEngine>> {
        if !BUILT || !enabled || !policy_allows() {
            return None;
        }
        let mut slot = self
            .engine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(engine) = slot.as_ref() {
            return Some(Arc::clone(engine));
        }
        let folder = ocr_folder(config_dir)?;
        match load(&folder) {
            Ok(engine) => {
                *slot = Some(Arc::clone(&engine));
                Some(engine)
            }
            Err(error) => {
                tracing::warn!("OCR is on but not available: {error}");
                None
            }
        }
    }
}

#[cfg(feature = "ocr")]
fn load(folder: &Path) -> Result<Arc<dyn OcrEngine>, String> {
    use dimo_vision::onnx::{OnnxOcr, OnnxOptions};
    let engine = OnnxOcr::load(folder, &runtime_library(folder), OnnxOptions::default())
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(engine))
}

#[cfg(not(feature = "ocr"))]
fn load(_folder: &Path) -> Result<Arc<dyn OcrEngine>, String> {
    Err("this build has no OCR engine".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_files_are_named() {
        let dir = tempfile::tempdir().unwrap();
        let missing = missing_files(dir.path());
        // Three model files and the runtime library, unless DIMO_ORT_LIBRARY names one.
        assert!(missing.len() >= 3, "{missing:?}");
        let manifest = Manifest::shipped().unwrap();
        assert!(missing.contains(&manifest.models.detection.file));
        for file in [
            &manifest.models.detection.file,
            &manifest.models.recognition.file,
            &manifest.models.dictionary.file,
        ] {
            std::fs::write(dir.path().join(file), b"x").unwrap();
        }
        std::fs::write(dir.path().join(runtime_file_name()), b"x").unwrap();
        if std::env::var_os(RUNTIME_ENV).is_none() {
            assert_eq!(missing_files(dir.path()), Vec::<String>::new());
        }
    }

    #[test]
    fn the_folder_is_in_the_config_directory() {
        if std::env::var_os(MODELS_ENV).is_some() {
            return;
        }
        let folder = ocr_folder(Some(Path::new("/config"))).unwrap();
        assert_eq!(folder, Path::new("/config").join(OCR_FOLDER));
        assert_eq!(ocr_folder(None), None);
    }

    // FR-SET-03: off unless switched on; without the feature never.
    #[test]
    fn the_engine_needs_the_switch() {
        let state = OcrState::default();
        let dir = tempfile::tempdir().unwrap();
        assert!(state.engine(false, Some(dir.path())).is_none());
        // On, but nothing in the folder: no engine, no panic.
        assert!(state.engine(true, Some(dir.path())).is_none());
    }
}
