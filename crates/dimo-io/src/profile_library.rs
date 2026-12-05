//! The profile library of a user: a folder of profile TOML files (FR-SET-01, FR-SET-02).
//!
//! One file per profile, named after the profile (`customer-a.toml`); the file name without
//! the extension is the profile's `id` in the app. The folder belongs to the user and may be
//! edited by hand, so every operation tolerates what it finds:
//!
//! - [`ProfileLibrary::list`] never fails. A file that cannot be read or does not hold a valid
//!   profile is listed with its [`ProfileError`], and the other profiles stay usable.
//! - Names are unique in the folder, compared without regard to case. Creating, renaming and
//!   importing a profile whose name another file already has is refused with
//!   [`LibraryError::NameTaken`]; saving a profile under its own name is not a clash.
//! - File names derive from the profile name ([`file_stem`]) and are made unique with a number.
//!   Renaming a profile renames its file.
//! - An id from outside (the webview) is checked ([`valid_id`]) before it becomes a path.

use std::fs;
use std::path::{Path, PathBuf};

use dimo_core::Profile;

use crate::profile::{self, EXTENSION, ProfileError};

/// Longest file name stem made from a profile name.
const MAX_STEM: usize = 60;

/// Why a library operation failed.
#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    /// No profile with this id.
    #[error("no profile with id {0:?} in the library")]
    NotFound(String),
    /// The text is not an id this library makes.
    #[error("{0:?} is not a profile id")]
    InvalidId(String),
    /// Another profile has this name.
    #[error("a profile named {0:?} exists already")]
    NameTaken(String),
    /// The file or the profile in it cannot be used.
    #[error(transparent)]
    Profile(#[from] ProfileError),
    /// The folder or a file could not be read, written or removed.
    #[error("{path}: {source}")]
    Io {
        /// The path.
        path: String,
        /// The cause.
        source: std::io::Error,
    },
}

impl LibraryError {
    fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }
}

/// One file of the library.
#[derive(Debug)]
pub struct LibraryEntry {
    /// File name without the extension.
    pub id: String,
    /// The profile, or why the file cannot be used.
    pub profile: Result<Profile, ProfileError>,
}

/// A folder with profile files.
#[derive(Debug, Clone)]
pub struct ProfileLibrary {
    dir: PathBuf,
}

impl ProfileLibrary {
    /// The library in `dir`. The folder is created when the first profile is written.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_of(&self, id: &str) -> Result<PathBuf, LibraryError> {
        if !valid_id(id) {
            return Err(LibraryError::InvalidId(id.to_owned()));
        }
        Ok(self.dir.join(format!("{id}.{EXTENSION}")))
    }

    /// Every `.toml` file of the folder: valid profiles by name (case ignored), then the files
    /// that cannot be used by file name. A missing folder is an empty library.
    pub fn list(&self) -> Vec<LibraryEntry> {
        let Ok(listing) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut entries: Vec<LibraryEntry> = listing
            .filter_map(Result::ok)
            .filter_map(|file| {
                let path = file.path();
                let is_toml = path.extension().is_some_and(|e| e == EXTENSION);
                if !is_toml || !file.file_type().is_ok_and(|t| t.is_file()) {
                    return None;
                }
                let id = path.file_stem()?.to_str()?.to_owned();
                // A file the library would never address (odd characters, upper case) is
                // still listed, so the user sees why a copied file does not work.
                Some(LibraryEntry {
                    profile: profile::load(&path),
                    id,
                })
            })
            .collect();
        entries.sort_by_cached_key(|e| match &e.profile {
            Ok(p) => (false, p.profile.name.to_lowercase(), e.id.clone()),
            Err(_) => (true, e.id.to_lowercase(), e.id.clone()),
        });
        entries
    }

    /// The profile with this id.
    pub fn get(&self, id: &str) -> Result<Profile, LibraryError> {
        let path = self.path_of(id)?;
        if !path.is_file() {
            return Err(LibraryError::NotFound(id.to_owned()));
        }
        Ok(profile::load(&path)?)
    }

    /// Stores `profile` as a new file and returns its id. Refused if another profile has the
    /// name.
    pub fn create(&self, profile: &Profile) -> Result<String, LibraryError> {
        profile
            .validate()
            .map_err(|rule| LibraryError::Profile(ProfileError::Invalid(rule)))?;
        self.ensure_name_free(&profile.profile.name, None)?;
        let id = self.free_id(&profile.profile.name)?;
        self.write(&id, profile)?;
        Ok(id)
    }

    /// Replaces the profile `id`. If the name changed the file is renamed, and the new id is
    /// returned (else `id` itself). Refused if another profile has the new name.
    pub fn update(&self, id: &str, profile: &Profile) -> Result<String, LibraryError> {
        let path = self.path_of(id)?;
        if !path.is_file() {
            return Err(LibraryError::NotFound(id.to_owned()));
        }
        profile
            .validate()
            .map_err(|rule| LibraryError::Profile(ProfileError::Invalid(rule)))?;
        self.ensure_name_free(&profile.profile.name, Some(id))?;
        // The file keeps its name while the profile keeps its name (a case change included).
        let wanted = file_stem(&profile.profile.name);
        let keeps_file = id == wanted || id.strip_prefix(&wanted).is_some_and(is_number_suffix);
        let new_id = if keeps_file {
            id.to_owned()
        } else {
            self.free_id_except(&profile.profile.name, id)?
        };
        self.write(&new_id, profile)?;
        if new_id != id {
            fs::remove_file(&path).map_err(|e| LibraryError::io(&path, e))?;
        }
        Ok(new_id)
    }

    /// Gives the profile `id` another name, see [`Self::update`].
    pub fn rename(&self, id: &str, name: &str) -> Result<String, LibraryError> {
        let mut profile = self.get(id)?;
        name.trim().clone_into(&mut profile.profile.name);
        self.update(id, &profile)
    }

    /// Removes the profile file. The projects that hold a snapshot of it keep that.
    pub fn delete(&self, id: &str) -> Result<(), LibraryError> {
        let path = self.path_of(id)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(LibraryError::NotFound(id.to_owned()))
            }
            Err(e) => Err(LibraryError::io(&path, e)),
        }
    }

    /// Reads the profile file `from` and stores it in the library. Returns the id and the
    /// profile. Refused if the file is no valid profile or another profile has its name.
    pub fn import(&self, from: &Path) -> Result<(String, Profile), LibraryError> {
        let profile = profile::load(from)?;
        let id = self.create(&profile)?;
        Ok((id, profile))
    }

    /// Writes the profile `id` to the file `to` (FR-SET-02), replacing it.
    pub fn export(&self, id: &str, to: &Path) -> Result<(), LibraryError> {
        let profile = self.get(id)?;
        profile::save(to, &profile)?;
        Ok(())
    }

    /// The file name a profile of this name is exported under, with the extension.
    pub fn export_file_name(name: &str) -> String {
        format!("{}.{EXTENSION}", file_stem(name))
    }

    fn write(&self, id: &str, profile: &Profile) -> Result<(), LibraryError> {
        fs::create_dir_all(&self.dir).map_err(|e| LibraryError::io(&self.dir, e))?;
        profile::save(&self.path_of(id)?, profile)?;
        Ok(())
    }

    fn ensure_name_free(&self, name: &str, own_id: Option<&str>) -> Result<(), LibraryError> {
        let wanted = name.to_lowercase();
        let taken = self.list().iter().any(|e| {
            Some(e.id.as_str()) != own_id
                && e.profile
                    .as_ref()
                    .is_ok_and(|p| p.profile.name.to_lowercase() == wanted)
        });
        if taken {
            Err(LibraryError::NameTaken(name.to_owned()))
        } else {
            Ok(())
        }
    }

    fn free_id(&self, name: &str) -> Result<String, LibraryError> {
        self.free_id_except(name, "")
    }

    /// An id for `name` that no file uses, except `own`.
    fn free_id_except(&self, name: &str, own: &str) -> Result<String, LibraryError> {
        let stem = file_stem(name);
        let mut id = stem.clone();
        for n in 2..10_000 {
            if id == own || !self.path_of(&id)?.exists() {
                return Ok(id);
            }
            id = format!("{stem}-{n}");
        }
        Err(LibraryError::NameTaken(name.to_owned()))
    }
}

/// True for the ids this library makes: lower case letters, digits and `-`, 1 to 70 characters.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 70
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn is_number_suffix(rest: &str) -> bool {
    rest.strip_prefix('-')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The file name stem for a profile name: ASCII letters and digits in lower case, every other
/// run of characters one `-`, at most 60 characters; `profile` for a name without any.
pub fn file_stem(name: &str) -> String {
    let mut stem = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            stem.push(c.to_ascii_lowercase());
        } else if !stem.ends_with('-') && !stem.is_empty() {
            stem.push('-');
        }
    }
    stem.truncate(MAX_STEM);
    let stem = stem.trim_end_matches('-');
    if stem.is_empty() {
        "profile".to_owned()
    } else {
        stem.to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    fn library() -> (tempfile::TempDir, ProfileLibrary) {
        let dir = tempfile::tempdir().unwrap();
        let library = ProfileLibrary::new(dir.path().join("profiles"));
        (dir, library)
    }

    #[test]
    fn stems_are_plain() {
        assert_eq!(file_stem("Customer A, aerospace"), "customer-a-aerospace");
        assert_eq!(file_stem("  Müller & Söhne "), "m-ller-s-hne");
        assert_eq!(file_stem("???"), "profile");
        assert_eq!(file_stem(&"x".repeat(100)).len(), MAX_STEM);
        assert!(
            valid_id("a-b-2")
                && !valid_id("A")
                && !valid_id("a/b")
                && !valid_id("..")
                && !valid_id("")
        );
    }

    #[test]
    fn profiles_are_created_listed_renamed_and_deleted() {
        let (_dir, library) = library();
        assert!(library.list().is_empty(), "no folder yet");
        let mut a = Profile::named("Customer A");
        a.balloon.size_mm = 7.0;
        let id = library.create(&a).unwrap();
        assert_eq!(id, "customer-a");
        let b_id = library.create(&Profile::named("customer b")).unwrap();
        assert_eq!(library.get(&id).unwrap(), a);
        let names: Vec<_> = library
            .list()
            .into_iter()
            .map(|e| e.profile.unwrap().profile.name)
            .collect();
        assert_eq!(names, ["Customer A", "customer b"]);

        // Same name, other case: a clash. A name that makes the same file name is not.
        assert!(matches!(
            library.create(&Profile::named("CUSTOMER a")),
            Err(LibraryError::NameTaken(_))
        ));
        let second = library.create(&Profile::named("Customer, A")).unwrap();
        assert_eq!(second, "customer-a-2");

        // Rename keeps the content, moves the file, refuses a taken name.
        let renamed = library.rename(&id, "Aerospace A").unwrap();
        assert_eq!(renamed, "aerospace-a");
        assert!(matches!(library.get(&id), Err(LibraryError::NotFound(_))));
        assert_eq!(library.get(&renamed).unwrap().balloon.size_mm, 7.0);
        assert!(matches!(
            library.rename(&renamed, "Customer B"),
            Err(LibraryError::NameTaken(_))
        ));
        // Saving under its own name changes the file, not the name.
        let mut edited = library.get(&renamed).unwrap();
        edited.balloon.size_mm = 8.0;
        assert_eq!(library.update(&renamed, &edited).unwrap(), renamed);
        edited.profile.name = "AEROSPACE A".into();
        assert_eq!(library.update(&renamed, &edited).unwrap(), renamed);
        assert_eq!(library.get(&renamed).unwrap().profile.name, "AEROSPACE A");
        // A numbered file keeps its number while its name keeps its stem.
        assert_eq!(
            library
                .update(&second, &Profile::named("Customer, A"))
                .unwrap(),
            second
        );

        library.delete(&b_id).unwrap();
        assert!(matches!(
            library.delete(&b_id),
            Err(LibraryError::NotFound(_))
        ));
        assert_eq!(library.list().len(), 2);
        assert!(matches!(
            library.get("../x"),
            Err(LibraryError::InvalidId(_))
        ));
        assert!(matches!(
            library.update("gone", &a),
            Err(LibraryError::NotFound(_))
        ));
    }

    #[test]
    fn invalid_files_are_listed_and_break_nothing() {
        let (_dir, library) = library();
        library.create(&Profile::named("Good")).unwrap();
        let dir = library.dir();
        fs::write(dir.join("broken.toml"), "this is = = not toml").unwrap();
        fs::write(
            dir.join("typo.toml"),
            "[profile]\nname = \"Typo\"\n[numbering]\nstrategi = 1\n",
        )
        .unwrap();
        fs::write(dir.join("nameless.toml"), "[balloon]\nsize_mm = 5.0\n").unwrap();
        fs::write(dir.join("notes.txt"), "not a profile file").unwrap();
        fs::create_dir(dir.join("folder.toml")).unwrap();

        let entries = library.list();
        let ids: Vec<_> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["good", "broken", "nameless", "typo"]);
        assert!(entries[0].profile.is_ok());
        assert!(matches!(entries[1].profile, Err(ProfileError::Toml(_))));
        assert!(matches!(entries[2].profile, Err(ProfileError::Invalid(_))));
        assert!(matches!(
            entries[3].profile,
            Err(ProfileError::UnknownKey(_))
        ));
        assert!(matches!(
            library.get("broken"),
            Err(LibraryError::Profile(_))
        ));
        // A broken file does not block its neighbours.
        library.create(&Profile::named("Other")).unwrap();
        assert_eq!(
            library.list().iter().filter(|e| e.profile.is_ok()).count(),
            2
        );
    }

    #[test]
    fn profiles_are_imported_and_exported_as_files() {
        let (dir, library) = library();
        let mut profile = Profile::named("Shared");
        profile.classification.critical_markers = vec!["CC".into()];
        profile.export.templates = vec!["check-sheet".into()];
        let id = library.create(&profile).unwrap();
        let file = dir.path().join("out").join("shared.toml");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        library.export(&id, &file).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            crate::profile::to_toml(&profile).unwrap()
        );

        // Importing into another library, and into one that has the name already.
        let other = ProfileLibrary::new(dir.path().join("other"));
        let (new_id, imported) = other.import(&file).unwrap();
        assert_eq!((new_id.as_str(), &imported), ("shared", &profile));
        assert!(matches!(
            other.import(&file),
            Err(LibraryError::NameTaken(_))
        ));
        let bad = dir.path().join("bad.toml");
        fs::write(&bad, "[profile]\nname = \"\"\n").unwrap();
        assert!(matches!(other.import(&bad), Err(LibraryError::Profile(_))));
        assert!(matches!(
            other.import(&dir.path().join("missing.toml")),
            Err(LibraryError::Profile(ProfileError::Io { .. }))
        ));
        assert_eq!(other.list().len(), 1);
        assert_eq!(
            ProfileLibrary::export_file_name("Shared, A"),
            "shared-a.toml"
        );
    }
}
