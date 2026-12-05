//! Headless command line tool for DimoMark: the library part, shared by the binary and its tests.
//!
//! The commands of the binary are plain functions here, each returning an [`error::Output`]
//! (standard output, standard error, exit code) or an [`error::CliError`]; only `main` prints.

pub mod auto_evaluation;
pub mod batch;
pub mod detect;
pub mod env;
pub mod error;
pub mod evaluation;
pub mod export;
pub mod frames_evaluation;
pub mod layout_evaluation;
pub mod list;
pub mod outputs;
pub mod project;
