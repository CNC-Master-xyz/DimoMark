//! Template packs (FR-EXP-08): one file that carries one or more report template sets, so
//! templates can be shared, versioned and moved between computers.
//!
//! A pack is a ZIP archive, extension [`PACK_EXTENSION`]. Each template set is a folder of the
//! archive named like the set id:
//!
//! ```text
//! acme-forms.dimopack
//!   acme-forms/template.toml
//!   acme-forms/inspection-report.typ
//!   acme-forms/labels.toml
//! ```
//!
//! An archive with `template.toml` at its top level holds exactly one set and any folder name
//! is accepted for it. Reading is strict about what a ZIP can smuggle in (paths outside the
//! set, links, encryption, size) and writing is deterministic (FR-EXP-11, rule 11): entries
//! sorted by path, stored without compression, fixed time stamps and permissions, so the same
//! sets give the same bytes on every platform.

use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, System, ZipArchive, ZipWriter};

use crate::template::{MAX_FILE_BYTES, MAX_SET_BYTES, TemplateProblem, TemplateReason, safe_path};
use crate::{MANIFEST, TemplateSet};

/// File name extension of a pack, without the dot.
pub const PACK_EXTENSION: &str = "dimopack";

/// Most entries in a pack.
pub const MAX_PACK_ENTRIES: usize = 1024;

/// One template set found in a pack, or why it cannot be used. A bad set does not hide the
/// others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackSet {
    /// The folder of the set in the archive, empty for a set at the top level.
    pub folder: String,
    /// The set, checked as [`TemplateSet::from_user_files`] checks it.
    pub set: Result<TemplateSet, TemplateProblem>,
}

fn pack_problem(detail: impl Into<String>) -> TemplateProblem {
    TemplateProblem::new(TemplateReason::PackInvalid, detail)
}

/// Junk that archive tools add; it is skipped, not read.
fn is_junk(name: &str) -> bool {
    name.split('/').any(|segment| {
        segment == "__MACOSX" || segment == ".DS_Store" || segment.eq_ignore_ascii_case("Thumbs.db")
    })
}

/// The files of one set: path inside the set and content.
type Files = Vec<(String, Vec<u8>)>;

/// The template sets of the pack `bytes`, in archive order of their folders.
///
/// The pack as a whole is refused ([`TemplateReason::PackInvalid`], [`TemplateReason::TooLarge`],
/// [`TemplateReason::PackEmpty`]) when it is not a ZIP archive or an entry is not allowed:
/// a path that leaves its folder, an absolute or backslash path, a link, an encrypted file, too
/// many entries or too many bytes. A set that is wrong inside is reported in its own
/// [`PackSet::set`].
pub fn read_pack(bytes: &[u8]) -> Result<Vec<PackSet>, TemplateProblem> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| pack_problem(format!("not a template pack: {e}")))?;
    if archive.len() > MAX_PACK_ENTRIES {
        return Err(TemplateProblem::new(
            TemplateReason::TooLarge,
            format!("a pack has at most {MAX_PACK_ENTRIES} entries"),
        ));
    }
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|e| pack_problem(format!("entry {index}: {e}")))?;
        let name = file.name().to_owned();
        if file.is_dir() || is_junk(&name) {
            continue;
        }
        if !safe_path(&name) {
            return Err(pack_problem(format!("the entry {name:?} is not allowed")));
        }
        if files.iter().any(|(known, _)| *known == name) {
            return Err(pack_problem(format!(
                "the entry {name} is in the pack twice"
            )));
        }
        if file.encrypted() || file.is_symlink() {
            return Err(pack_problem(format!(
                "the entry {name} is encrypted or a link"
            )));
        }
        let mut data = Vec::new();
        file.take(MAX_FILE_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|e| pack_problem(format!("{name}: {e}")))?;
        if data.len() > MAX_FILE_BYTES {
            return Err(TemplateProblem::new(
                TemplateReason::TooLarge,
                format!("{name} is larger than {} MiB", MAX_FILE_BYTES >> 20),
            ));
        }
        total = total.saturating_add(data.len());
        if total > MAX_SET_BYTES * 2 {
            return Err(TemplateProblem::new(
                TemplateReason::TooLarge,
                "the pack is too large",
            ));
        }
        files.push((name, data));
    }

    // One set at the top level, or one set per folder.
    let mut groups: Vec<(String, Files)> = Vec::new();
    if files.iter().any(|(name, _)| name == MANIFEST) {
        groups.push((String::new(), files));
    } else {
        for (name, data) in files {
            let Some((folder, rest)) = name.split_once('/') else {
                return Err(pack_problem(format!(
                    "the file {name} is outside a template folder"
                )));
            };
            match groups.iter_mut().find(|(known, _)| known == folder) {
                Some((_, group)) => group.push((rest.to_owned(), data)),
                None => groups.push((folder.to_owned(), vec![(rest.to_owned(), data)])),
            }
        }
    }
    if groups.is_empty() {
        return Err(TemplateProblem::new(
            TemplateReason::PackEmpty,
            "the pack holds no template set",
        ));
    }
    Ok(groups
        .into_iter()
        .map(|(folder, files)| PackSet {
            folder,
            set: TemplateSet::from_user_files(files),
        })
        .collect())
}

/// The pack of `sets`: each set in a folder named like its id, sorted by id. Any set can be
/// packed, the bundled ones too (a starting point for an own template: change its id before it
/// is imported again). The same sets give the same bytes.
pub fn write_pack(sets: &[&TemplateSet]) -> Result<Vec<u8>, TemplateProblem> {
    let mut sorted: Vec<&TemplateSet> = sets.to_vec();
    sorted.sort_by(|a, b| a.id().cmp(b.id()));
    if let Some(pair) = sorted.windows(2).find(|pair| pair[0].id() == pair[1].id()) {
        return Err(TemplateProblem::new(
            TemplateReason::IdTaken,
            format!("two sets have the id {}", pair[0].id()),
        ));
    }
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(DateTime::default())
        .unix_permissions(0o644)
        .system(System::Unix);
    let failed = |e: &dyn std::fmt::Display| pack_problem(format!("cannot write the pack: {e}"));
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for set in sorted {
        for (path, data) in set.files() {
            writer
                .start_file(format!("{}/{path}", set.id()), options)
                .map_err(|e| failed(&e))?;
            writer.write_all(data).map_err(|e| failed(&e))?;
        }
    }
    Ok(writer.finish().map_err(|e| failed(&e))?.into_inner())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]
pub(crate) mod tests {
    use super::*;

    const MANIFEST_TEXT: &str = r#"
id = "acme-forms"
version = 2
labels = "labels.toml"

[[documents]]
name = "inspection-report"
main = "report.typ"
"#;
    const LABELS: &str = "[en]\ntitle = \"Report\"\n[de]\ntitle = \"Bericht\"\n";

    pub(crate) fn acme() -> TemplateSet {
        TemplateSet::from_user_files([
            (MANIFEST.to_owned(), MANIFEST_TEXT.as_bytes().to_vec()),
            ("report.typ".to_owned(), b"= Hello".to_vec()),
            ("labels.toml".to_owned(), LABELS.as_bytes().to_vec()),
        ])
        .unwrap()
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in entries {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn a_pack_round_trips_and_is_deterministic() {
        let set = acme();
        let bytes = write_pack(&[&set]).unwrap();
        assert_eq!(bytes, write_pack(&[&set]).unwrap());
        let found = read_pack(&bytes).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].folder, "acme-forms");
        assert_eq!(found[0].set.as_ref().unwrap(), &set);
        // The bundled set can be packed as a starting point; reading it back is refused
        // because its id is reserved.
        let bundled = TemplateSet::bundled("dimo-default").unwrap();
        let both = write_pack(&[&set, &bundled]).unwrap();
        let found = read_pack(&both).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].folder, "acme-forms");
        assert_eq!(
            found[1].set.as_ref().unwrap_err().reason,
            TemplateReason::IdReserved
        );
        // Order of the argument does not matter.
        assert_eq!(both, write_pack(&[&bundled, &set]).unwrap());
    }

    #[test]
    fn a_set_at_the_top_level_is_one_set() {
        let bytes = zip_of(&[
            (MANIFEST, MANIFEST_TEXT.as_bytes()),
            ("report.typ", b"= Hi"),
            ("labels.toml", LABELS.as_bytes()),
            (".DS_Store", b"junk"),
            ("__MACOSX/._report.typ", b"junk"),
        ]);
        let found = read_pack(&bytes).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].folder, "");
        assert_eq!(found[0].set.as_ref().unwrap().id(), "acme-forms");
    }

    #[test]
    fn one_bad_set_does_not_hide_the_others() {
        let bytes = zip_of(&[
            ("good/template.toml", MANIFEST_TEXT.as_bytes()),
            ("good/report.typ", b"x"),
            ("good/labels.toml", LABELS.as_bytes()),
            ("broken/template.toml", b"id = "),
            ("empty/readme.txt", b"hi"),
        ]);
        let found = read_pack(&bytes).unwrap();
        let reasons: Vec<_> = found
            .iter()
            .map(|p| (p.folder.as_str(), p.set.as_ref().err().map(|e| e.reason)))
            .collect();
        assert_eq!(
            reasons,
            [
                ("good", None),
                ("broken", Some(TemplateReason::ManifestInvalid)),
                ("empty", Some(TemplateReason::ManifestMissing)),
            ]
        );
    }

    /// Table driven: whole packs that are refused.
    #[test]
    fn unusable_packs_are_refused() {
        let cases: Vec<(&str, Vec<u8>, TemplateReason)> = vec![
            ("not a zip", b"hello".to_vec(), TemplateReason::PackInvalid),
            ("empty zip", zip_of(&[]), TemplateReason::PackEmpty),
            (
                "only folders and junk",
                zip_of(&[(".DS_Store", b"x")]),
                TemplateReason::PackEmpty,
            ),
            (
                "path leaves the folder",
                zip_of(&[("a/../../evil.typ", b"x")]),
                TemplateReason::PackInvalid,
            ),
            (
                "absolute path",
                zip_of(&[("/etc/passwd", b"x")]),
                TemplateReason::PackInvalid,
            ),
            (
                "backslash path",
                zip_of(&[("a\\b.typ", b"x")]),
                TemplateReason::PackInvalid,
            ),
            (
                "loose file next to folders",
                zip_of(&[("notes.txt", b"x"), ("a/template.toml", b"x")]),
                TemplateReason::PackInvalid,
            ),
        ];
        for (name, bytes, reason) in cases {
            let error = read_pack(&bytes).expect_err(name);
            assert_eq!(error.reason, reason, "{name}: {error}");
        }
    }

    #[test]
    fn large_files_are_refused() {
        let big = vec![b'x'; MAX_FILE_BYTES + 1];
        let bytes = zip_of(&[("a/template.toml", &big)]);
        assert_eq!(
            read_pack(&bytes).unwrap_err().reason,
            TemplateReason::TooLarge
        );
    }
}
