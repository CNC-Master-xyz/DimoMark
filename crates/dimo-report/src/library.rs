//! The user's report templates on disk (FR-EXP-07, FR-EXP-08): a folder with one subfolder per
//! template set.
//!
//! ```text
//! templates/
//!   acme-forms/            a template set, folder name = its id
//!     template.toml
//!     report.typ
//!   my-check-sheet/
//! ```
//!
//! The folder belongs to the user and may be edited by hand, for example kept under version
//! control, so every operation tolerates what it finds:
//!
//! - [`TemplateLibrary::list`] never fails. A subfolder that is not a usable template set is
//!   listed with its [`TemplateProblem`], and the other sets stay usable. Entries whose name
//!   starts with a dot (`.git`) are not templates and are skipped, inside a set as well.
//! - The id of an entry is the id of its manifest; the first folder in name order that has an
//!   id keeps it, a later one is listed as [`TemplateReason::IdTaken`].
//! - A folder name from outside (the webview) is checked ([`valid_folder`]) before it becomes
//!   a path, and symbolic links are never followed.
//! - Importing a pack never replaces an installed set (the user may have edited it): a set
//!   with an id that is installed already is skipped with [`TemplateReason::IdTaken`].
//!
//! Rendering never reads these files: a [`TemplateSet`] is loaded into memory first and the
//! Typst world serves from memory (NFR-SEC-05).

use std::fs;
use std::path::{Path, PathBuf};

use crate::pack::{PackSet, read_pack, write_pack};
use crate::template::{TemplateProblem, TemplateReason, check_limits, valid_id};
use crate::{MANIFEST, TemplateSet};

/// How deep a template folder may nest.
const MAX_DEPTH: usize = 8;

/// One subfolder of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    /// Name of the folder; names the entry for removal.
    pub folder: String,
    /// The set, or why the folder cannot be used.
    pub set: Result<TemplateSet, TemplateProblem>,
}

/// A set of a pack that was not installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// Folder of the set in the pack, empty for a set at the top level.
    pub folder: String,
    /// Id of the set if its manifest could be read.
    pub id: Option<String>,
    /// Why not.
    pub problem: TemplateProblem,
}

/// What importing a pack did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportReport {
    /// Ids of the installed sets, in pack order.
    pub imported: Vec<String>,
    /// The sets that were left out, each with its reason.
    pub skipped: Vec<Skipped>,
}

/// A folder with template sets.
#[derive(Debug, Clone)]
pub struct TemplateLibrary {
    dir: PathBuf,
}

fn unreadable(path: &Path, error: &std::io::Error) -> TemplateProblem {
    TemplateProblem::new(
        TemplateReason::Unreadable,
        format!("{}: {error}", path.display()),
    )
}

/// True if `name` can be a folder of the library: a plain name without separators that does not
/// start with a dot.
pub fn valid_folder(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && name.len() <= 255
}

impl TemplateLibrary {
    /// The library in `dir`. The folder is created when the first set is installed.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Every subfolder, by name. A missing folder is an empty library.
    pub fn list(&self) -> Vec<LibraryEntry> {
        let Ok(listing) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut folders: Vec<(String, PathBuf)> = listing
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                valid_folder(&name).then(|| (name, entry.path()))
            })
            .collect();
        folders.sort();
        let mut seen: Vec<String> = Vec::new();
        folders
            .into_iter()
            .map(|(folder, path)| {
                let set = read_folder(&path).and_then(|set| {
                    if seen.iter().any(|id| id == set.id()) {
                        return Err(TemplateProblem::new(
                            TemplateReason::IdTaken,
                            format!("another template folder has the id {}", set.id()),
                        ));
                    }
                    seen.push(set.id().to_owned());
                    Ok(set)
                });
                LibraryEntry { folder, set }
            })
            .collect()
    }

    /// The usable set with this id.
    pub fn find(&self, id: &str) -> Option<TemplateSet> {
        self.list()
            .into_iter()
            .filter_map(|entry| entry.set.ok())
            .find(|set| set.id() == id)
    }

    /// Installs `set` as the folder `<id>`. Refused if a folder of that name or a set with
    /// that id exists.
    pub fn install(&self, set: &TemplateSet) -> Result<(), TemplateProblem> {
        let id = set.id();
        if !valid_id(id) {
            return Err(TemplateProblem::new(
                TemplateReason::IdInvalid,
                format!("{id:?} is not a template id"),
            ));
        }
        let target = self.dir.join(id);
        if target.exists() || self.find(id).is_some() {
            return Err(TemplateProblem::new(
                TemplateReason::IdTaken,
                format!("a template with the id {id} is installed already"),
            ));
        }
        fs::create_dir_all(&self.dir).map_err(|e| unreadable(&self.dir, &e))?;
        // Written beside the target and renamed, so a failed install leaves no half set.
        let staging = self.dir.join(format!(".installing-{id}"));
        if staging.exists() {
            fs::remove_dir_all(&staging).map_err(|e| unreadable(&staging, &e))?;
        }
        let written = write_files(set, &staging)
            .and_then(|()| fs::rename(&staging, &target).map_err(|e| unreadable(&target, &e)));
        if written.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        written
    }

    /// Installs the usable sets of the pack `bytes` that are not installed yet.
    pub fn import(&self, bytes: &[u8]) -> Result<ImportReport, TemplateProblem> {
        let mut report = ImportReport::default();
        for PackSet { folder, set } in read_pack(bytes)? {
            match set {
                Ok(set) => match self.install(&set) {
                    Ok(()) => report.imported.push(set.id().to_owned()),
                    Err(problem) => report.skipped.push(Skipped {
                        folder,
                        id: Some(set.id().to_owned()),
                        problem,
                    }),
                },
                Err(problem) => report.skipped.push(Skipped {
                    folder,
                    id: None,
                    problem,
                }),
            }
        }
        Ok(report)
    }

    /// The pack of the installed sets with these ids.
    pub fn export(&self, ids: &[String]) -> Result<Vec<u8>, TemplateProblem> {
        let sets: Vec<TemplateSet> = ids
            .iter()
            .map(|id| {
                self.find(id).ok_or_else(|| {
                    TemplateProblem::new(
                        TemplateReason::FileMissing,
                        format!("no installed template with the id {id}"),
                    )
                })
            })
            .collect::<Result<_, _>>()?;
        write_pack(&sets.iter().collect::<Vec<_>>())
    }

    /// Deletes the template folder `folder` (and so the template). The user's own files in it
    /// go with it; the app asks before.
    pub fn remove(&self, folder: &str) -> Result<(), TemplateProblem> {
        if !valid_folder(folder) {
            return Err(TemplateProblem::new(
                TemplateReason::PathInvalid,
                format!("{folder:?} is not a template folder"),
            ));
        }
        let path = self.dir.join(folder);
        let meta = fs::symlink_metadata(&path).map_err(|e| unreadable(&path, &e))?;
        if !meta.is_dir() {
            return Err(TemplateProblem::new(
                TemplateReason::PathInvalid,
                format!("{folder} is not a folder"),
            ));
        }
        fs::remove_dir_all(&path).map_err(|e| unreadable(&path, &e))
    }
}

fn write_files(set: &TemplateSet, dir: &Path) -> Result<(), TemplateProblem> {
    for (path, data) in set.files() {
        let target = dir.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| unreadable(parent, &e))?;
        }
        fs::write(&target, data).map_err(|e| unreadable(&target, &e))?;
    }
    Ok(())
}

/// The template set in the folder `dir`, checked as [`TemplateSet::from_user_files`] checks a
/// set. Entries whose name starts with a dot are left out; links and file names that are not
/// UTF-8 are refused.
pub fn read_folder(dir: &Path) -> Result<TemplateSet, TemplateProblem> {
    let mut files = Vec::new();
    collect(dir, "", 0, &mut files)?;
    if !files.iter().any(|(path, _)| path == MANIFEST) {
        return Err(TemplateProblem::new(
            TemplateReason::ManifestMissing,
            format!("{MANIFEST} is missing"),
        ));
    }
    TemplateSet::from_user_files(files)
}

fn collect(
    dir: &Path,
    prefix: &str,
    depth: usize,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), TemplateProblem> {
    if depth > MAX_DEPTH {
        return Err(TemplateProblem::new(
            TemplateReason::TooLarge,
            format!(
                "{} is nested deeper than {MAX_DEPTH} folders",
                dir.display()
            ),
        ));
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| unreadable(dir, &e))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            return Err(TemplateProblem::new(
                TemplateReason::PathInvalid,
                format!("the file name {} is not valid text", path.display()),
            ));
        };
        if name.starts_with('.') {
            continue;
        }
        let relative = format!("{prefix}{name}");
        let kind = entry.file_type().map_err(|e| unreadable(&path, &e))?;
        if kind.is_symlink() {
            return Err(TemplateProblem::new(
                TemplateReason::PathInvalid,
                format!("{relative} is a link; links are not followed"),
            ));
        }
        if kind.is_dir() {
            collect(&path, &format!("{relative}/"), depth + 1, files)?;
        } else if kind.is_file() {
            // Sizes first, so a huge file is never read.
            let len = entry.metadata().map_err(|e| unreadable(&path, &e))?.len();
            let len = usize::try_from(len).unwrap_or(usize::MAX);
            let sizes = files
                .iter()
                .map(|(p, d)| (p.as_str(), d.len()))
                .chain([(relative.as_str(), len)]);
            check_limits(sizes)?;
            let data = fs::read(&path).map_err(|e| unreadable(&path, &e))?;
            files.push((relative, data));
        }
    }
    Ok(())
}

/// The one template set at `path`, for the command line: a template folder or a pack with
/// exactly one set (FR-EXP-08).
pub fn load_path(path: &Path) -> Result<TemplateSet, TemplateProblem> {
    if path.is_dir() {
        return read_folder(path);
    }
    let bytes = fs::read(path).map_err(|e| unreadable(path, &e))?;
    let mut sets = read_pack(&bytes)?;
    if sets.len() != 1 {
        return Err(TemplateProblem::new(
            TemplateReason::PackInvalid,
            format!("the pack holds {} template sets, expected one", sets.len()),
        ));
    }
    sets.remove(0).set
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]
mod tests {
    use super::*;
    use crate::pack::tests::acme;

    fn library() -> (tempfile::TempDir, TemplateLibrary) {
        let dir = tempfile::tempdir().unwrap();
        let library = TemplateLibrary::new(dir.path().join("templates"));
        (dir, library)
    }

    fn ids(library: &TemplateLibrary) -> Vec<(String, Option<TemplateReason>)> {
        library
            .list()
            .into_iter()
            .map(|e| (e.folder, e.set.err().map(|p| p.reason)))
            .collect()
    }

    #[test]
    fn a_missing_folder_is_an_empty_library() {
        let (_dir, library) = library();
        assert_eq!(library.list(), []);
        assert!(library.find("acme-forms").is_none());
    }

    #[test]
    fn sets_are_installed_listed_exported_and_removed() {
        let (_dir, library) = library();
        let set = acme();
        library.install(&set).unwrap();
        assert_eq!(ids(&library), [("acme-forms".to_owned(), None)]);
        assert_eq!(library.find("acme-forms").unwrap(), set);
        // The id is taken, in the folder and by id.
        assert_eq!(
            library.install(&set).unwrap_err().reason,
            TemplateReason::IdTaken
        );
        // Export, then import elsewhere: the same set.
        let pack = library.export(&["acme-forms".to_owned()]).unwrap();
        let (_other_dir, other) = self::library();
        let report = other.import(&pack).unwrap();
        assert_eq!(report.imported, ["acme-forms"]);
        assert_eq!(report.skipped, []);
        assert_eq!(other.find("acme-forms").unwrap(), set);
        // Importing again skips the installed set and leaves it alone.
        let again = other.import(&pack).unwrap();
        assert_eq!(again.imported, Vec::<String>::new());
        assert_eq!(again.skipped[0].problem.reason, TemplateReason::IdTaken);
        assert_eq!(again.skipped[0].id.as_deref(), Some("acme-forms"));
        assert_eq!(
            library.export(&["nope".to_owned()]).unwrap_err().reason,
            TemplateReason::FileMissing
        );
        library.remove("acme-forms").unwrap();
        assert_eq!(library.list(), []);
        assert!(library.remove("acme-forms").is_err());
    }

    #[test]
    fn folders_edited_by_hand_are_listed_with_their_problems() {
        let (_dir, library) = library();
        library.install(&acme()).unwrap();
        let root = library.dir();
        // A folder without manifest, one with a broken manifest, one with a copy of the id,
        // a dot folder and a loose file.
        fs::create_dir_all(root.join("empty")).unwrap();
        fs::create_dir_all(root.join("broken")).unwrap();
        fs::write(
            root.join("broken").join(MANIFEST),
            "id = \"x\"\nbogus = 1\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("copy of acme")).unwrap();
        for (path, data) in acme().files() {
            fs::write(root.join("copy of acme").join(path), data).unwrap();
        }
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("notes.txt"), "x").unwrap();
        assert_eq!(
            ids(&library),
            [
                ("acme-forms".to_owned(), None),
                ("broken".to_owned(), Some(TemplateReason::ManifestInvalid)),
                ("copy of acme".to_owned(), Some(TemplateReason::IdTaken)),
                ("empty".to_owned(), Some(TemplateReason::ManifestMissing)),
            ]
        );
        // A broken folder can be removed by its name; names with separators cannot.
        library.remove("broken").unwrap();
        for bad in ["", "..", "../x", "a/b", ".git", "a\\b"] {
            assert_eq!(
                library.remove(bad).unwrap_err().reason,
                TemplateReason::PathInvalid,
                "{bad:?}"
            );
        }
    }

    #[test]
    fn dot_entries_inside_a_set_are_not_part_of_it() {
        let (_dir, library) = library();
        let set = acme();
        library.install(&set).unwrap();
        let folder = library.dir().join("acme-forms");
        fs::create_dir_all(folder.join(".git")).unwrap();
        fs::write(folder.join(".git").join("HEAD"), "ref").unwrap();
        fs::write(folder.join(".gitignore"), "x").unwrap();
        assert_eq!(library.find("acme-forms").unwrap(), set);
    }

    #[test]
    fn a_pack_with_a_bad_set_installs_the_good_ones() {
        let (_dir, library) = library();
        let good = acme();
        let bundled = TemplateSet::bundled("dimo-default").unwrap();
        let pack = write_pack(&[&good, &bundled]).unwrap();
        let report = library.import(&pack).unwrap();
        assert_eq!(report.imported, ["acme-forms"]);
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(report.skipped[0].problem.reason, TemplateReason::IdReserved);
        assert_eq!(library.list().len(), 1);
        assert_eq!(
            library.import(b"nonsense").unwrap_err().reason,
            TemplateReason::PackInvalid
        );
    }

    #[test]
    fn a_path_is_a_folder_or_a_pack_with_one_set() {
        let (dir, library) = library();
        let set = acme();
        library.install(&set).unwrap();
        assert_eq!(load_path(&library.dir().join("acme-forms")).unwrap(), set);
        let pack_path = dir.path().join("one.dimopack");
        fs::write(&pack_path, write_pack(&[&set]).unwrap()).unwrap();
        assert_eq!(load_path(&pack_path).unwrap(), set);
        let two = dir.path().join("two.dimopack");
        let bundled = TemplateSet::bundled("dimo-default").unwrap();
        fs::write(&two, write_pack(&[&set, &bundled]).unwrap()).unwrap();
        assert_eq!(
            load_path(&two).unwrap_err().reason,
            TemplateReason::PackInvalid
        );
        assert_eq!(
            load_path(&dir.path().join("missing")).unwrap_err().reason,
            TemplateReason::Unreadable
        );
    }
}
