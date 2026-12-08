//! The model manifest (`data/models/manifest.toml`, D-04, D-40) and the checksum gate.
//!
//! Model files are not committed; the owner fetches them with `scripts/fetch-models.sh` and
//! enters their SHA-256 in the manifest. [`ModelFiles::verified`] reads a model file only if
//! the manifest has a checksum for it and the file matches. An empty checksum is refused: an
//! unchecked file is never given to the runtime.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::engine::OcrError;

/// The manifest that ships with this build.
const SHIPPED: &str = include_str!("../../../data/models/manifest.toml");

/// One file of a model.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ModelFile {
    /// File name in the models folder.
    pub file: String,
    /// Where the fetch script downloads it from.
    pub url: String,
    /// Lowercase hex SHA-256; empty until the owner enters it.
    pub sha256: String,
    /// SPDX license of the file.
    pub license: String,
    /// What the file is and where it comes from.
    pub source: String,
}

/// The models of the OCR engine.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ModelFiles {
    /// Text detection model.
    pub detection: ModelFile,
    /// Text recognition model.
    pub recognition: ModelFile,
    /// Character list of the recognition model.
    pub dictionary: ModelFile,
}

/// One archive of the runtime.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RuntimeArchive {
    /// Archive file name below the base URL.
    pub archive: String,
    /// SHA-256 of the archive; empty until the owner enters it.
    pub sha256: String,
    /// Path of the library inside the archive.
    pub library: String,
}

/// The inference runtime.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Runtime {
    /// Release version.
    pub version: String,
    /// Download folder of the archives.
    pub base_url: String,
    /// SPDX license.
    pub license: String,
    /// Archive per target (`win-x64`, `linux-x64`, `mac-arm64`).
    #[serde(flatten)]
    pub targets: BTreeMap<String, RuntimeArchive>,
}

/// The model manifest.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    /// Version of the model set, stored on proposals.
    pub version: String,
    /// The model files.
    pub models: ModelFiles,
    /// The runtime.
    pub runtime: Runtime,
}

impl Manifest {
    /// Parses manifest text.
    pub fn parse(text: &str) -> Result<Self, OcrError> {
        toml::from_str(text).map_err(|e| OcrError::Manifest(e.to_string()))
    }

    /// The manifest of this build.
    pub fn shipped() -> Result<Self, OcrError> {
        Self::parse(SHIPPED)
    }

    /// The runtime library below `folder` (the fetch script's `vendor/onnxruntime/<target>`)
    /// for the target of this build, if the manifest lists one.
    pub fn runtime_library(&self, folder: &Path) -> Option<PathBuf> {
        let target = host_target()?;
        let archive = self.runtime.targets.get(target)?;
        Some(folder.join(target).join(&archive.library))
    }
}

/// Environment variable naming the folder with the model files (development and tests).
pub const MODELS_ENV: &str = "DIMO_OCR_MODELS";

/// Environment variable naming the ONNX Runtime library file (development and tests).
pub const RUNTIME_ENV: &str = "DIMO_ORT_LIBRARY";

/// File name of the ONNX Runtime library on this operating system, as a user copies it next
/// to the models.
pub fn runtime_file_name() -> String {
    format!(
        "{}onnxruntime{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    )
}

/// Where the fetch scripts put the files in a checkout at `root`: the models folder and the
/// runtime library of this target. [`MODELS_ENV`] and [`RUNTIME_ENV`] override them.
pub fn development_paths(root: &Path) -> (PathBuf, Option<PathBuf>) {
    let models = std::env::var_os(MODELS_ENV)
        .filter(|v| !v.is_empty())
        .map_or_else(|| root.join("vendor").join("models"), PathBuf::from);
    let runtime = std::env::var_os(RUNTIME_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            Manifest::shipped()
                .ok()?
                .runtime_library(&root.join("vendor").join("onnxruntime"))
        });
    (models, runtime)
}

/// The target name of this build as the manifest and the fetch scripts use it.
pub fn host_target() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("win-x64"),
        ("windows", "aarch64") => Some("win-arm64"),
        ("linux", "x86_64") => Some("linux-x64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        ("macos", "aarch64") => Some("mac-arm64"),
        ("macos", "x86_64") => Some("mac-x64"),
        _ => None,
    }
}

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

impl ModelFile {
    /// The bytes of this file in `folder`, if its checksum is in the manifest and matches.
    pub fn verified(&self, folder: &Path) -> Result<Vec<u8>, OcrError> {
        let expected = self.sha256.trim().to_ascii_lowercase();
        if expected.is_empty() {
            return Err(OcrError::MissingChecksum {
                file: self.file.clone(),
            });
        }
        let path = folder.join(&self.file);
        let bytes = std::fs::read(&path).map_err(|source| OcrError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let actual = sha256_hex(&bytes);
        if actual != expected {
            return Err(OcrError::ChecksumMismatch {
                file: self.file.clone(),
                expected,
                actual,
            });
        }
        Ok(bytes)
    }
}

/// The verified bytes of every model file in `folder`.
#[derive(Debug, Clone)]
pub struct VerifiedModels {
    /// Detection model.
    pub detection: Vec<u8>,
    /// Recognition model.
    pub recognition: Vec<u8>,
    /// Character list, UTF-8.
    pub dictionary: String,
}

impl ModelFiles {
    /// Reads and checks all three files (see the module docs).
    pub fn verified(&self, folder: &Path) -> Result<VerifiedModels, OcrError> {
        let detection = self.detection.verified(folder)?;
        let recognition = self.recognition.verified(folder)?;
        let dictionary = String::from_utf8(self.dictionary.verified(folder)?).map_err(|_| {
            OcrError::Manifest(format!("{} is not UTF-8 text", self.dictionary.file))
        })?;
        Ok(VerifiedModels {
            detection,
            recognition,
            dictionary,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_manifest_parses() {
        let manifest = Manifest::shipped().unwrap();
        assert_eq!(manifest.version, "pp-ocrv5-mobile");
        for file in [
            &manifest.models.detection,
            &manifest.models.recognition,
            &manifest.models.dictionary,
        ] {
            assert_eq!(file.license, "Apache-2.0");
            assert!(file.url.starts_with("https://"), "{}", file.url);
        }
        assert_eq!(manifest.runtime.license, "MIT");
        assert!(manifest.runtime.targets.contains_key("win-x64"));
        let library = manifest.runtime_library(Path::new("vendor/onnxruntime"));
        if host_target().is_some_and(|t| manifest.runtime.targets.contains_key(t)) {
            assert!(library.unwrap().starts_with("vendor/onnxruntime"));
        }
    }

    fn file(name: &str, sha256: &str) -> ModelFile {
        ModelFile {
            file: name.to_owned(),
            url: String::new(),
            sha256: sha256.to_owned(),
            license: "Apache-2.0".to_owned(),
            source: String::new(),
        }
    }

    // D-40: a model loads only with a matching checksum; an empty checksum is refused.
    #[test]
    fn only_checked_files_are_read() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("m.onnx"), b"model").unwrap();
        let right = sha256_hex(b"model");
        assert_eq!(
            file("m.onnx", &right).verified(dir.path()).unwrap(),
            b"model"
        );
        assert_eq!(
            file("m.onnx", &right.to_uppercase())
                .verified(dir.path())
                .unwrap(),
            b"model"
        );
        assert!(matches!(
            file("m.onnx", "").verified(dir.path()),
            Err(OcrError::MissingChecksum { .. })
        ));
        assert!(matches!(
            file("m.onnx", &"0".repeat(64)).verified(dir.path()),
            Err(OcrError::ChecksumMismatch { .. })
        ));
        assert!(matches!(
            file("missing.onnx", &right).verified(dir.path()),
            Err(OcrError::Io { .. })
        ));
    }

    #[test]
    fn sha256_of_known_bytes() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
