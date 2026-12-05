//! `dimo new`: a project from a drawing file, with a customer profile, a general tolerance and
//! a sheet unit (FR-AUT-01, FR-SET-01).
//!
//! The project is made with the same functions as in the app ([`create_from_drawing_file`],
//! [`Command::ApplyProfile`], [`Command::UpdateToleranceSettings`], [`Command::UpdateSheet`]);
//! the settings are one undo step. The project is not autosaved: the file written at the end
//! is the result. IDs are sequential and the time may be fixed with `SOURCE_DATE_EPOCH`
//! ([`CliEnvironment`]), so the same drawing and options give the same file.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use dimo_core::characteristic::Unit;
use dimo_core::project::TableClass;
use dimo_core::{Command, Environment, SheetField, TableRef, ToleranceField};
use dimo_io::lock::LockOwner;
use dimo_io::project::{Layout, NewProject, ProjectSession, create_from_drawing_file};
use dimo_pdf::PdfEngine;
use dimo_tolerance::{ClassChoice, GeneralDesignation, TableSet};
use serde::Serialize;

use crate::env::CliEnvironment;
use crate::error::CliError;

/// What `dimo new` is asked to do besides importing the drawing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewOptions {
    /// General tolerance as written on drawings, such as `ISO 2768-mK`. Wins over the one of
    /// the profile.
    pub general: Option<String>,
    /// Length unit of every sheet; the default of a new project is mm (D-20).
    pub unit: Option<Unit>,
    /// A customer profile file (`profile.toml`, FR-SET-02).
    pub profile: Option<PathBuf>,
    /// Replace an existing output file.
    pub force: bool,
}

/// What a new project holds, for the output of `dimo new` (`--json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewReport {
    /// The project file.
    pub project: String,
    /// File name of the drawing.
    pub drawing: String,
    /// SHA-256 of the drawing file.
    pub sha256: String,
    /// Number of sheets.
    pub sheets: usize,
    /// General tolerance applied (the designation as given), if any.
    pub general: Option<String>,
    /// Name of the profile applied, if any.
    pub profile: Option<String>,
    /// Length unit set on every sheet, if one was given.
    pub unit: Option<Unit>,
}

/// A new project that is not saved yet, so a caller can add to it before [`Self::save`].
#[derive(Debug)]
pub struct Prepared {
    /// The project session.
    pub session: ProjectSession,
    /// What to tell about it.
    pub report: NewReport,
}

/// The unit named `name` on the command line (`mm`, `in`).
pub fn parse_unit(name: &str) -> Result<Unit, String> {
    match name {
        "mm" => Ok(Unit::Mm),
        "in" => Ok(Unit::In),
        _ => Err(format!("unknown unit {name:?}, expected mm or in")),
    }
}

/// Imports `drawing` as a new project in memory and applies `options`. Nothing is written
/// except through [`Prepared::save`].
pub fn prepare(
    engine: &PdfEngine,
    drawing: &Path,
    options: &NewOptions,
    env: &mut CliEnvironment,
) -> Result<Prepared, CliError> {
    let profile = options
        .profile
        .as_deref()
        .map(|path| {
            dimo_io::profile::load(path)
                .map_err(|e| CliError::usage(format!("cannot use the profile: {e}")))
        })
        .transpose()?;
    // The general tolerance of the command line wins over the one of the profile.
    let general_text = options
        .general
        .clone()
        .or_else(|| {
            profile
                .as_ref()
                .map(|p| p.tolerance.default_general.clone())
        })
        .filter(|text| !text.trim().is_empty());
    let (general, general_geometric) = match &general_text {
        Some(text) => resolve_general(text)?,
        None => (None, None),
    };

    let created = create_from_drawing_file(drawing, engine, NewProject::default(), env)
        .map_err(|e| CliError::usage(format!("cannot import {}: {e}", drawing.display())))?;
    let mut session = created.session;

    let mut commands = Vec::new();
    if let Some(profile) = &profile {
        commands.push(Command::ApplyProfile {
            profile: Box::new(profile.clone()),
            general: general.clone(),
            general_geometric: general_geometric.clone(),
        });
    } else if general.is_some() || general_geometric.is_some() {
        let values = [
            general.clone().map(|c| ToleranceField::General(Some(c))),
            general_geometric
                .clone()
                .map(|c| ToleranceField::GeneralGeometric(Some(c))),
        ];
        commands.push(Command::UpdateToleranceSettings {
            values: values.into_iter().flatten().collect(),
        });
    }
    if let Some(unit) = options.unit
        && let Some(revision) = session.project().current_revision()
    {
        for sheet in &revision.sheets {
            commands.push(Command::UpdateSheet {
                sheet: sheet.id,
                values: vec![SheetField::Unit(unit)],
            });
        }
    }
    if !commands.is_empty() {
        session
            .execute(Command::Batch { commands }, env)
            .map_err(|e| CliError::usage(format!("cannot apply the settings: {e}")))?;
    }

    let project = session.project();
    let revision = project
        .current_revision()
        .ok_or_else(|| CliError::Failed("the new project has no drawing".into()))?;
    let report = NewReport {
        project: String::new(),
        drawing: revision.file_name.clone(),
        sha256: revision.sha256.to_hex(),
        sheets: revision.sheets.len(),
        general: general_text,
        profile: profile.map(|p| p.profile.name),
        unit: options.unit,
    };
    Ok(Prepared { session, report })
}

impl Prepared {
    /// Writes the project to `out` (a ZIP file) and returns what to tell about it. Refuses to
    /// replace an existing file unless `force`.
    pub fn save(
        mut self,
        out: &Path,
        force: bool,
        env: &mut CliEnvironment,
    ) -> Result<NewReport, CliError> {
        if out.exists() && !force {
            return Err(CliError::usage(format!(
                "{} exists; pass --force to replace it",
                out.display()
            )));
        }
        let owner = LockOwner {
            user: env.user_name(),
            pid: std::process::id(),
            since: env.now(),
        };
        self.session
            .save_as(out, Layout::Zip, &owner)
            .map_err(|e| CliError::usage(format!("cannot write {}: {e}", out.display())))?;
        self.report.project = out.display().to_string();
        Ok(self.report)
    }
}

/// Makes the project at `out` from `drawing`: [`prepare`] and save.
pub fn new_project(
    engine: &PdfEngine,
    drawing: &Path,
    out: &Path,
    options: &NewOptions,
    env: &mut CliEnvironment,
) -> Result<NewReport, CliError> {
    // Checked before the drawing is read, so a mistake costs nothing.
    if out.exists() && !options.force {
        return Err(CliError::usage(format!(
            "{} exists; pass --force to replace it",
            out.display()
        )));
    }
    prepare(engine, drawing, options, env)?.save(out, options.force, env)
}

/// The text of the `new` command for standard output.
pub fn describe(report: &NewReport) -> String {
    let mut text = format!(
        "created {} from {} ({} sheet{})\n",
        report.project,
        report.drawing,
        report.sheets,
        if report.sheets == 1 { "" } else { "s" }
    );
    if let Some(general) = &report.general {
        let _ = writeln!(text, "general tolerance: {general}");
    }
    if let Some(profile) = &report.profile {
        let _ = writeln!(text, "profile: {profile}");
    }
    text
}

/// The general tolerance and the general geometric tolerance a designation such as
/// `ISO 2768-mK` names, as the project settings store them (FR-TOL-02, FR-TOL-03).
fn resolve_general(text: &str) -> Result<(Option<TableClass>, Option<TableClass>), CliError> {
    let designation = GeneralDesignation::parse(text).ok_or_else(|| {
        CliError::usage(format!(
            "{text:?} is not a general tolerance designation, for example \"ISO 2768-mK\""
        ))
    })?;
    let tables = TableSet::shipped_shared()
        .map_err(|e| CliError::usage(format!("the tolerance tables do not load: {e}")))?;
    let class_of = |choice: Option<ClassChoice>, geometric: bool| -> Result<_, CliError> {
        let Some(choice) = choice else {
            return Ok(None);
        };
        let table = tables.get(choice.table).ok_or_else(|| {
            CliError::usage(format!(
                "table {} is not available in this build of DimoMark",
                choice.table
            ))
        })?;
        let classes = if geometric {
            table.geometric_classes()
        } else {
            table.classes()
        };
        if !classes.contains(&choice.class) {
            return Err(CliError::usage(format!(
                "table {} has no class {:?}",
                choice.table, choice.class
            )));
        }
        Ok(Some(TableClass {
            table: TableRef {
                id: choice.table.to_owned(),
                version: table.header().version,
            },
            class: choice.class,
        }))
    };
    Ok((
        class_of(designation.dimensional, false)?,
        class_of(designation.geometric, true)?,
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    #[test]
    fn units_parse() {
        assert_eq!(parse_unit("mm"), Ok(Unit::Mm));
        assert_eq!(parse_unit("in"), Ok(Unit::In));
        assert!(parse_unit("deg").is_err());
    }

    #[test]
    fn designations_resolve_to_table_classes() {
        let (general, geometric) = resolve_general("ISO 2768-mK").unwrap();
        assert_eq!(general.unwrap().class, "m");
        let geometric = geometric.unwrap();
        assert_eq!(geometric.class, "K");
        assert_eq!(geometric.table.id, "iso-2768-2");
        assert!(resolve_general("DIN 7168").is_err());
    }
}
