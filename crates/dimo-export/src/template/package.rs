//! The ZIP package of a workbook: reading parts and writing a new package in which every part
//! that is not replaced is copied as it is, compressed bytes included (FR-EXP-05, FR-EXP-11).
//!
//! The written package has the entries of the template in their order, all with the same fixed
//! time, so the same template and the same project give the same bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use super::TemplateError;

/// Most bytes one part may unpack to; a larger one is refused (compression bomb).
const MAX_PART_BYTES: u64 = 64 * 1024 * 1024;

/// Most entries a package may have.
const MAX_ENTRIES: usize = 10_000;

fn damaged(what: impl std::fmt::Display) -> TemplateError {
    TemplateError::Damaged(what.to_string())
}

/// A workbook file held in memory.
#[derive(Debug, Clone)]
pub(super) struct Package {
    bytes: Vec<u8>,
    names: Vec<String>,
}

impl Package {
    /// Opens `bytes` as a ZIP package.
    pub(super) fn open(bytes: Vec<u8>) -> Result<Self, TemplateError> {
        let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).map_err(damaged)?;
        if archive.len() > MAX_ENTRIES {
            return Err(damaged("too many parts"));
        }
        let mut names = Vec::with_capacity(archive.len());
        for index in 0..archive.len() {
            let file = archive.by_index_raw(index).map_err(damaged)?;
            if file.encrypted() {
                return Err(TemplateError::Unsupported);
            }
            names.push(file.name().to_owned());
        }
        drop(archive);
        Ok(Self { bytes, names })
    }

    /// True if the package has a part of this name.
    pub(super) fn has(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }

    /// The bytes of a part, `None` if it is not there.
    pub(super) fn part(&self, name: &str) -> Result<Option<Vec<u8>>, TemplateError> {
        if !self.has(name) {
            return Ok(None);
        }
        let mut archive = ZipArchive::new(Cursor::new(self.bytes.as_slice())).map_err(damaged)?;
        let file = archive.by_name(name).map_err(damaged)?;
        if file.size() > MAX_PART_BYTES {
            return Err(TemplateError::TooLarge);
        }
        let mut data = Vec::new();
        file.take(MAX_PART_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(damaged)?;
        if u64::try_from(data.len()).unwrap_or(u64::MAX) > MAX_PART_BYTES {
            return Err(TemplateError::TooLarge);
        }
        Ok(Some(data))
    }

    /// The text of a part, `None` if it is not there.
    pub(super) fn text(&self, name: &str) -> Result<Option<String>, TemplateError> {
        self.part(name)?
            .map(|data| {
                String::from_utf8(data).map_err(|_| damaged(format!("{name} is not UTF-8")))
            })
            .transpose()
    }

    /// A new package: `replaced` parts get new content, `removed` parts are left out, every
    /// other part is copied without being unpacked.
    pub(super) fn write(
        &self,
        replaced: &BTreeMap<String, Vec<u8>>,
        removed: &BTreeSet<String>,
    ) -> Result<Vec<u8>, TemplateError> {
        let mut archive = ZipArchive::new(Cursor::new(self.bytes.as_slice())).map_err(damaged)?;
        let time = DateTime::default();
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(time)
            .unix_permissions(0o644);
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for index in 0..archive.len() {
            let file = archive.by_index_raw(index).map_err(damaged)?;
            let name = file.name().to_owned();
            if removed.contains(&name) {
                continue;
            }
            if let Some(data) = replaced.get(&name) {
                writer.start_file(name.as_str(), options).map_err(damaged)?;
                writer.write_all(data).map_err(damaged)?;
            } else {
                writer
                    .raw_copy_file_touch(file, time, Some(0o644))
                    .map_err(damaged)?;
            }
        }
        Ok(writer.finish().map_err(damaged)?.into_inner())
    }
}
