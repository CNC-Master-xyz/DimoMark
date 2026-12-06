//! Project container, migrations, and imports and exports of inspection data.
//!
//! - [`export`]: characteristic list as CSV and XLSX (T1.4).
//! - [`project`]: the `.dimo` project file (ZIP or folder), schema versions and migrations,
//!   drawing import, and [`project::ProjectSession`] for an open project (T1.3).
//! - [`journal`]: the autosave journal and crash recovery (NFR-REL-01, D-28).
//! - [`autosave`]: autosave of projects that were never saved, in the app data folder.
//! - [`lock`]: guard against two instances editing the same project.
//! - [`results_file`]: result files (CSV, XLSX) read into a table of cells (A.4).
//! - [`qif`]: QIF plans and results, a subset (A.26).

pub mod autosave;
pub mod export;
pub mod journal;
pub mod lock;
pub mod profile;
pub mod profile_library;
pub mod project;
pub mod qif;
pub mod results_file;
