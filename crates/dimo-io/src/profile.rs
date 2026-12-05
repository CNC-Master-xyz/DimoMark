//! Customer profiles as TOML files (data model 07 "Profiles and data files", FR-SET-01,
//! FR-SET-02).
//!
//! A profile file has one table per section of [`Profile`]: `[profile]`, `[numbering]`,
//! `[balloon]`, `[tolerance]`, `[classification]` and `[export]`.
//!
//! - Writing is deterministic: sections and keys in the order of the Rust type, so the same
//!   profile always gives the same text (rule 11).
//! - Reading is lenient about what is missing and strict about what is there: a section or key
//!   that is left out gets the value of [`Profile::default`], an unknown section or key is an
//!   error (a typing mistake must not silently change nothing), and the result is checked with
//!   [`Profile::validate`]. Only `[profile] name` has no usable default.
//!
//! The snapshot `profile.toml` inside a project container is written with [`to_toml`] from
//! `Project::profile`; `project.json` stays the source when a project is read.

use std::fs;
use std::path::Path;

use dimo_core::Profile;

use crate::project::write_atomic;

/// Largest profile file that is read.
pub const MAX_PROFILE_BYTES: u64 = 1024 * 1024;

/// File extension of profile files, without the dot.
pub const EXTENSION: &str = "toml";

/// Why a profile could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    /// The file could not be read or written.
    #[error("profile file {path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// The cause.
        source: std::io::Error,
    },
    /// The file is larger than [`MAX_PROFILE_BYTES`].
    #[error("profile file is larger than {MAX_PROFILE_BYTES} bytes")]
    TooLarge,
    /// The text is not TOML, or a value has the wrong type.
    #[error("profile is not valid TOML: {0}")]
    Toml(String),
    /// A section or key the profile format does not have.
    #[error("profile has an unknown entry: {0}")]
    UnknownKey(String),
    /// The values break a rule of [`Profile::validate`].
    #[error("invalid profile: {0}")]
    Invalid(&'static str),
}

/// The profile as TOML text. Deterministic; ends with a newline.
pub fn to_toml(profile: &Profile) -> Result<String, ProfileError> {
    let mut text = toml::to_string(profile).map_err(|e| ProfileError::Toml(e.to_string()))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

/// Reads a profile from TOML text (see the module docs for what may be left out).
pub fn from_toml(text: &str) -> Result<Profile, ProfileError> {
    let toml_error = |e: &dyn std::fmt::Display| ProfileError::Toml(e.to_string());
    let file: toml::Table = toml::from_str(text).map_err(|e| toml_error(&e))?;
    let mut merged = toml::Table::try_from(Profile::default()).map_err(|e| toml_error(&e))?;
    for (section, value) in file {
        let Some(toml::Value::Table(known)) = merged.get_mut(&section) else {
            return Err(ProfileError::UnknownKey(format!("[{section}]")));
        };
        let toml::Value::Table(given) = value else {
            return Err(ProfileError::Toml(format!("{section} is not a table")));
        };
        for (key, value) in given {
            if !known.contains_key(&key) {
                return Err(ProfileError::UnknownKey(format!("{section}.{key}")));
            }
            known.insert(key, value);
        }
    }
    let profile: Profile = merged.try_into().map_err(|e| toml_error(&e))?;
    profile.validate().map_err(ProfileError::Invalid)?;
    Ok(profile)
}

/// Reads a profile file (FR-SET-02).
pub fn load(path: &Path) -> Result<Profile, ProfileError> {
    let io = |source| ProfileError::Io {
        path: path.display().to_string(),
        source,
    };
    if fs::metadata(path).map_err(io)?.len() > MAX_PROFILE_BYTES {
        return Err(ProfileError::TooLarge);
    }
    let bytes = fs::read(path).map_err(io)?;
    let text = String::from_utf8(bytes).map_err(|e| ProfileError::Toml(e.to_string()))?;
    from_toml(&text)
}

/// Writes a profile file, replacing it atomically (FR-SET-02). The profile is checked first.
pub fn save(path: &Path, profile: &Profile) -> Result<(), ProfileError> {
    profile.validate().map_err(ProfileError::Invalid)?;
    let text = to_toml(profile)?;
    write_atomic(path, text.as_bytes()).map_err(|e| ProfileError::Io {
        path: path.display().to_string(),
        source: std::io::Error::other(e.to_string()),
    })
}
