//! The export run of [`dimo_export`] as the shell drives it, without Tauri: begin on the app
//! session, produce into a file with progress and cancel. Tests drive it directly.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use dimo_core::Sha256Hex;
use dimo_export::{Cancelled, ProduceError, Sink, Step};
use dimo_pdf::PdfEngine;

use super::ExportRequest;
use crate::ipc::{CommandError, ExportReason};
use crate::job::JobStop;
pub use crate::session::ExportStart;
use crate::session::{AppSession, ExportSnapshot};

/// The bytes of an export of `snapshot`, through [`dimo_export::render`] like the CLI. Pure
/// apart from PDFium: same snapshot and request, same bytes (FR-EXP-11).
pub fn render(
    snapshot: &ExportSnapshot,
    request: &ExportRequest,
    engine: Option<&PdfEngine>,
) -> Result<Vec<u8>, CommandError> {
    Ok(dimo_export::render_with(
        &snapshot.source(),
        request.render_options(),
        snapshot.template.as_ref(),
        engine,
    )?)
}

/// Runs the steps of an export job: build, render, write (NFR-PERF-06). Checks `cancel`
/// before each step and reports progress through `progress`. Returns the SHA-256 of the
/// written file; on [`JobStop`] no file was written.
pub fn run_steps(
    snapshot: &ExportSnapshot,
    request: &ExportRequest,
    engine: Option<&PdfEngine>,
    path: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f64, &str),
) -> Result<Sha256Hex, JobStop> {
    let mut sink = FileSink {
        path,
        cancel,
        progress,
    };
    dimo_export::produce(snapshot, request.render_options(), engine, &mut sink).map_err(|error| {
        match error {
            ProduceError::Cancelled => JobStop::Cancelled,
            ProduceError::Export(e) => JobStop::Failed(e.into()),
            ProduceError::Write(e) => JobStop::Failed(e),
        }
    })
}

/// Where a job's export goes: progress to the frontend, the file through [`write_file`].
struct FileSink<'a> {
    path: &'a Path,
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(f64, &str),
}

impl Sink for FileSink<'_> {
    type Error = CommandError;

    fn step(&mut self, step: Step) -> Result<(), Cancelled> {
        if let Some(delay) = crate::dev::dev_export_delay() {
            std::thread::sleep(delay);
        }
        if self.cancel.load(Ordering::SeqCst) {
            return Err(Cancelled);
        }
        (self.progress)(step.fraction(), step.name());
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), CommandError> {
        write_file(self.path, bytes)
    }
}

/// Writes `bytes` to `path` through a unique temporary file in the same directory
/// ([`crate::fsio::write_atomic`]), so a failed or cancelled export never leaves half a file.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), CommandError> {
    if path.file_name().is_none() {
        return Err(CommandError::export(
            ExportReason::InvalidFileName,
            format_args!("{} is not a file name", path.display()),
        ));
    }
    crate::fsio::write_atomic(path, bytes).map_err(|e| CommandError::export_io(path, &e))
}

/// Starts the export of `request` on the open project
/// ([`AppSession::begin_export`]).
pub fn take_snapshot(
    session: &mut AppSession,
    request: &ExportRequest,
) -> Result<ExportStart, CommandError> {
    session.begin_export(request.format, request.issued)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_written_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("list.csv");
        write_file(&path, b"a,b\n").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a,b\n");
        let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(names.len(), 1, "no temporary file is left");
        let missing = dir.path().join("missing").join("list.csv");
        assert!(matches!(
            write_file(&missing, b"x"),
            Err(CommandError::Export {
                reason: ExportReason::WriteFailed,
                ..
            })
        ));
        assert!(!missing.exists());
    }
}
