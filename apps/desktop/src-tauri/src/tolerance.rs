//! Tolerance settings, explanations, re-interpretation and change history of the main window
//! (T2.8, FR-TOL-07, FR-TOL-08, FR-CHR-10, M2 decisions 2 to 4).
//!
//! The rules live in `dimo-tolerance` (tables, import check, explanations), `dimo-detect`
//! (re-interpretation) and `dimo-core` (history); this module reads the open project, runs them
//! and sends the resulting document commands through the session, so every change is one undo
//! step and journaled. The settings themselves change with the document command
//! `set_tolerance_settings` through [`crate::project::execute`].

use std::path::Path;

use dimo_core::{CharId, Command, HistoryEntry, TableRef, ToleranceField, Unit};
use dimo_detect::ToleranceEngine;
use dimo_tolerance::{
    ContextError, ExplainValues, MAX_TABLE_BYTES, ProjectContextError, TableImportError,
    TableImportPlan, TableKind, TableSet, ToleranceContext, plan_table_import,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, WebviewWindow};

use crate::dialogs::{self, DevOverride, Filter};
use crate::ipc::{CommandError, InternalReason, RejectReason, TableImportReason};
use crate::project::{emit_patched, with_session};
use crate::recognition::parse_shorter_leg;
use crate::session::{AppSession, ProjectPatched};
use dimo_core::Language;

/// What a tolerance table is used for (data/tolerances README).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TableUse {
    /// General tolerances by size range and class.
    General,
    /// ISO system of limits and fits.
    Fit,
    /// A table of the user, stored in the project.
    Custom,
}

/// A tolerance table the project settings can name (M2 decision 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ToleranceTableInfo {
    /// Table id and version, as the settings name it.
    pub table: TableRef,
    /// Short name from the file.
    pub title: String,
    /// What it is used for.
    pub usage: TableUse,
    /// True until the owner verified the values (D-43): limits from it get a draft badge.
    pub draft: bool,
    /// Classes to choose from (columns of its general parts); empty for fit tables.
    pub classes: Vec<String>,
}

/// Result of importing a custom table (FR-TOL-07).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum TableImport {
    /// The file dialog was cancelled.
    Cancelled,
    /// The table is stored in the project and listed in its settings (one undo step).
    Imported {
        /// The table.
        table: TableRef,
        /// The change, also sent as `project-patched`.
        patched: ProjectPatched,
    },
    /// The project already holds this table in exactly this version and text; nothing changed
    /// and no undo step was made.
    Unchanged {
        /// The table.
        table: TableRef,
    },
    /// The file was refused; the project is unchanged.
    Invalid {
        /// Why, for the frontend to translate.
        reason: TableImportReason,
        /// Line of the file, counted from 1, if the error has one.
        line: Option<u32>,
        /// What is wrong, in English, naming the file: diagnostic text for the "Details" line.
        message: String,
    },
}

/// What changing the general tolerance offers (T3.13, M3 decision 22).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct GeneralOffer {
    /// Characteristics the update would change, at least 1.
    pub count: u32,
    /// True if the general tolerance was removed, so the update removes limits.
    pub removing: bool,
}

/// Result of updating tolerance settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct SettingsUpdated {
    /// The change as one undo step, also sent as `project-patched`.
    pub patched: ProjectPatched,
    /// If the general tolerance changed and characteristics would follow it: the offer to
    /// update them. `null` otherwise.
    pub general_offer: Option<GeneralOffer>,
}

/// Result of re-interpreting characteristics (T2.8).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct Reinterpreted {
    /// The change as one undo step, also sent as `project-patched`; empty if nothing changed.
    pub patched: ProjectPatched,
    /// Characteristics read again with the current settings.
    pub reinterpreted: u32,
    /// Characteristics with limits edited by hand, left unchanged.
    pub skipped_manual: u32,
    /// Characteristics whose text is empty or not a callout, left unchanged.
    pub skipped_unreadable: u32,
}

/// What setting the shorter leg did with the limits (T2.9a).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LegOutcome {
    /// The text was read again with the leg; limits and rule follow it.
    Interpreted,
    /// Limits entered by hand were kept; only the leg is stored.
    ManualKept,
    /// The requirement text is empty or not a callout; only the leg is stored.
    Unreadable,
}

impl From<dimo_detect::LegOutcome> for LegOutcome {
    fn from(outcome: dimo_detect::LegOutcome) -> Self {
        match outcome {
            dimo_detect::LegOutcome::Interpreted => Self::Interpreted,
            dimo_detect::LegOutcome::ManualKept => Self::ManualKept,
            dimo_detect::LegOutcome::Unreadable => Self::Unreadable,
        }
    }
}

/// Result of setting the shorter leg of a characteristic (T2.9a).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct LegSet {
    /// The change as one undo step, also sent as `project-patched`.
    pub patched: ProjectPatched,
    /// What happened to the limits.
    pub outcome: LegOutcome,
}

fn count(items: &[CharId]) -> u32 {
    u32::try_from(items.len()).unwrap_or(u32::MAX)
}

pub(crate) fn tables_unavailable(error: &dimo_tolerance::TableError) -> CommandError {
    tracing::warn!("shipped tolerance tables do not load: {error}");
    CommandError::internal(
        InternalReason::ShippedTables,
        "the shipped tolerance tables cannot be loaded",
    )
}

fn unknown_characteristic(id: CharId) -> CommandError {
    dimo_core::CommandError::UnknownCharacteristic(id).into()
}

fn settings_refused(error: &ContextError) -> CommandError {
    CommandError::Rejected {
        reason: RejectReason::InvalidProjectSetting,
        message: error.to_string(),
    }
}

/// The tolerance context of the open project: settings, shipped and custom tables.
fn context(session: &AppSession) -> Result<ToleranceContext, CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let custom = session.custom_tables()?;
    ToleranceContext::of_project(
        &project.settings.tolerance,
        custom.iter().map(|(id, text)| (id.as_str(), text.as_str())),
    )
    .map_err(|error| match error {
        ProjectContextError::Shipped(error) => tables_unavailable(&error),
        ProjectContextError::Settings(error) => settings_refused(&error),
    })
}

/// The shipped tables and the custom tables of the open project (M2 decision 2).
pub fn tables(session: &AppSession) -> Result<Vec<ToleranceTableInfo>, CommandError> {
    // Settings that cannot be used (never saved that way) still show the shipped tables.
    let set = match context(session) {
        Ok(context) => context.tables().clone(),
        Err(CommandError::Rejected { .. }) => TableSet::shipped_shared()
            .map_err(tables_unavailable)?
            .clone(),
        Err(error) => return Err(error),
    };
    Ok(set
        .tables()
        .iter()
        .map(|table| {
            let header = table.header();
            ToleranceTableInfo {
                table: TableRef {
                    id: header.id.clone(),
                    version: header.version,
                },
                title: header.title.clone(),
                usage: match header.kind {
                    TableKind::General => TableUse::General,
                    TableKind::Fit => TableUse::Fit,
                    TableKind::Custom => TableUse::Custom,
                },
                draft: table.is_draft(),
                classes: table.classes(),
            }
        })
        .collect())
}

/// The explanation of the limits of characteristic `id` in `language` (FR-TOL-08), `null`
/// without a derivation.
pub fn explanation(
    session: &AppSession,
    id: CharId,
    language: Language,
) -> Result<Option<String>, CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let c = project
        .characteristic(id)
        .ok_or_else(|| unknown_characteristic(id))?;
    Ok(c.derivation
        .as_ref()
        .map(|d| dimo_tolerance::explain(d, &ExplainValues::from(c), language)))
}

/// Re-interprets the characteristics `ids` with the current settings as one undo step; limits
/// edited by hand are kept (T2.8).
pub fn reinterpret(
    session: &mut AppSession,
    ids: &[CharId],
) -> Result<Reinterpreted, CommandError> {
    let engine = ToleranceEngine::new(context(session)?);
    let project = session.project().ok_or(CommandError::NoProject)?;
    let plan = dimo_detect::reinterpret(project, ids, &engine);
    let command = plan.command.unwrap_or(Command::Batch {
        commands: Vec::new(),
    });
    Ok(Reinterpreted {
        patched: session.execute(command)?,
        reinterpreted: count(&plan.reinterpreted),
        skipped_manual: count(&plan.skipped_manual),
        skipped_unreadable: count(&plan.skipped_unreadable),
    })
}

/// Sets single tolerance settings as one undo step ([`Command::UpdateToleranceSettings`]) and
/// says whether that calls for the offer of M3 decision 22: the general tolerance, or the
/// workpiece thickness it may depend on (FR-TOL-05), is another one than before and there are
/// characteristics that would follow it. Rust compares the
/// settings before and after, so the frontend decides nothing (rule 2, MF D.6).
pub fn update_settings(
    session: &mut AppSession,
    values: Vec<ToleranceField>,
) -> Result<SettingsUpdated, CommandError> {
    let before = general_key(session)?;
    let patched = session.execute(Command::UpdateToleranceSettings { values })?;
    let general_offer = offer_since(session, &before)?;
    Ok(SettingsUpdated {
        patched,
        general_offer,
    })
}

/// What the offer of decision 22 depends on: the general tolerance and the thickness.
pub type GeneralKey = (Option<dimo_core::TableClass>, Option<dimo_core::Length>);

/// The general tolerance and thickness of the open project, to compare before and after a
/// command with [`offer_since`].
pub fn general_key(session: &AppSession) -> Result<GeneralKey, CommandError> {
    session
        .project()
        .map(|p| {
            let tolerance = &p.settings.tolerance;
            (tolerance.general.clone(), tolerance.thickness)
        })
        .ok_or(CommandError::NoProject)
}

/// The offer of M3 decision 22 if the general tolerance or thickness differs from `before`
/// and characteristics would follow it.
pub fn offer_since(
    session: &AppSession,
    before: &GeneralKey,
) -> Result<Option<GeneralOffer>, CommandError> {
    let after = general_key(session)?;
    if &after == before {
        return Ok(None);
    }
    // The settings are stored; a list that cannot be built only means no offer.
    let candidates = general_update_candidates(session).unwrap_or_else(|error| {
        tracing::warn!("no general tolerance offer: {error}");
        Vec::new()
    });
    Ok((!candidates.is_empty()).then(|| GeneralOffer {
        count: count(&candidates),
        removing: after.0.is_none(),
    }))
}

/// Sets single tolerance settings as one undo step and returns the offer to update the
/// characteristics that follow the general tolerance, if it changed ([`update_settings`]).
#[tauri::command]
#[specta::specta]
pub async fn update_tolerance_settings(
    app: AppHandle,
    values: Vec<ToleranceField>,
) -> Result<SettingsUpdated, CommandError> {
    with_session(app, move |app, session| {
        let mut result = update_settings(session, values)?;
        result.patched = emit_patched(app, result.patched);
        Ok(result)
    })
    .await
}

/// The characteristics a new general tolerance would change (T3.13, M3 decision 22): rule "no
/// tolerance defined", a general tolerance or never interpreted, and whose values the current
/// settings change. Limits entered by hand and unreadable text are never listed.
pub fn general_update_candidates(session: &AppSession) -> Result<Vec<CharId>, CommandError> {
    let engine = ToleranceEngine::new(context(session)?);
    let project = session.project().ok_or(CommandError::NoProject)?;
    Ok(dimo_detect::general_tolerance_update(project, &engine).reinterpreted)
}

/// Gives the characteristics listed by [`general_update_candidates`] the current general
/// tolerance through the re-interpretation path, as one undo step (T3.13, M3 decision 22).
/// The list is computed again here, so it always matches the current project.
pub fn apply_general(session: &mut AppSession) -> Result<Reinterpreted, CommandError> {
    let engine = ToleranceEngine::new(context(session)?);
    let project = session.project().ok_or(CommandError::NoProject)?;
    let plan = dimo_detect::general_tolerance_update(project, &engine);
    let command = plan.command.unwrap_or(Command::Batch {
        commands: Vec::new(),
    });
    Ok(Reinterpreted {
        patched: session.execute(command)?,
        reinterpreted: count(&plan.reinterpreted),
        skipped_manual: 0,
        skipped_unreadable: 0,
    })
}

/// Sets the shorter leg of characteristic `id` (T2.9a): `leg` is typed in the unit of the
/// characteristic's sheet, `None` or empty text removes it. The requirement text is read again
/// with the leg and the current settings, by the rules of re-interpretation (limits entered by
/// hand stay), and the leg is stored in the same undo step.
pub fn apply_shorter_leg(
    session: &mut AppSession,
    id: CharId,
    leg: Option<&str>,
) -> Result<LegSet, CommandError> {
    let engine = ToleranceEngine::new(context(session)?);
    let project = session.project().ok_or(CommandError::NoProject)?;
    let c = project
        .characteristic(id)
        .ok_or_else(|| unknown_characteristic(id))?;
    let leg = parse_shorter_leg(leg, dimo_detect::sheet_unit(project, c))?;
    let change = dimo_detect::set_shorter_leg(project, id, leg, &engine)
        .ok_or_else(|| unknown_characteristic(id))?;
    Ok(LegSet {
        patched: session.execute(change.command)?,
        outcome: change.outcome.into(),
    })
}

/// Imports the custom table file at `path` (FR-TOL-07): reads and checks it, stores it in the
/// project and lists it in the settings as one undo step. The file is journaled with that step,
/// so a crash before saving keeps it (M2 decision 4).
pub fn import(session: &mut AppSession, path: &Path) -> Result<TableImport, CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let invalid = |reason, message: String| TableImport::Invalid {
        reason,
        line: None,
        message,
    };
    let too_big = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_TABLE_BYTES);
    if too_big {
        return Ok(invalid(
            TableImportReason::TooLarge,
            format!("{name}: the file is larger than 16 MiB"),
        ));
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Ok(invalid(
                TableImportReason::Unreadable,
                format!("{name}: cannot read the file: {error}"),
            ));
        }
    };
    // The rules are in `dimo_tolerance::plan_table_import`; the shell reads the file and
    // carries the plan out.
    let custom = session.custom_tables()?;
    let plan = plan_table_import(
        &project.settings.tolerance,
        custom.iter().map(|(id, text)| (id.as_str(), text.as_str())),
        &name,
        &bytes,
        dimo_io::project::sha256(&bytes),
    );
    match plan {
        Ok(TableImportPlan::Unchanged { table }) => Ok(TableImport::Unchanged { table }),
        Ok(TableImportPlan::Import { table, settings }) => {
            // The file first: settings never name a table the project does not hold.
            session.insert_table(bytes)?;
            let patched = session.execute(Command::SetToleranceSettings {
                settings: *settings,
            })?;
            Ok(TableImport::Imported { table, patched })
        }
        Err(TableImportError::TooLarge) => Ok(invalid(
            TableImportReason::TooLarge,
            format!("{name}: the file is larger than 16 MiB"),
        )),
        Err(TableImportError::NotText) => Ok(invalid(
            TableImportReason::NotText,
            format!("{name}: the file is not UTF-8 text"),
        )),
        Err(TableImportError::Shipped(error)) => Err(tables_unavailable(&error)),
        Err(TableImportError::Invalid(error)) => Ok(TableImport::Invalid {
            reason: TableImportReason::of(&error),
            line: error.line(),
            message: error.to_string(),
        }),
    }
}

/// The tolerance tables the project settings can name: shipped tables and the custom tables of
/// the open project, with their classes and draft state (M2 decision 2, D-43).
#[tauri::command]
#[specta::specta]
pub async fn tolerance_tables(app: AppHandle) -> Result<Vec<ToleranceTableInfo>, CommandError> {
    with_session(app, |_, session| tables(session)).await
}

/// The explanation of the limits of characteristic `id` in `language` (FR-TOL-08); `null` if
/// it has no derivation. Built by Rust from the stored derivation, never stored itself.
#[tauri::command]
#[specta::specta]
pub async fn explain_characteristic(
    app: AppHandle,
    id: CharId,
    language: Language,
) -> Result<Option<String>, CommandError> {
    with_session(app, move |_, session| explanation(session, id, language)).await
}

/// Change history of characteristic `id` from the audit log, oldest first (FR-CHR-10).
#[tauri::command]
#[specta::specta]
pub async fn characteristic_history(
    app: AppHandle,
    id: CharId,
) -> Result<Vec<HistoryEntry>, CommandError> {
    with_session(app, move |_, session| session.characteristic_history(id)).await
}

/// Reads the characteristics `ids` again with the current tolerance settings, as one undo
/// step. Characteristics with limits edited by hand are left unchanged (T2.8).
#[tauri::command]
#[specta::specta]
pub async fn reinterpret_characteristics(
    app: AppHandle,
    ids: Vec<CharId>,
) -> Result<Reinterpreted, CommandError> {
    with_session(app, move |app, session| {
        let mut result = reinterpret(session, &ids)?;
        result.patched = emit_patched(app, result.patched);
        Ok(result)
    })
    .await
}

/// Gives the characteristics without tolerance or with a general tolerance the current general
/// tolerance, as one undo step (T3.13, M3 decision 22). Limits entered by hand never change.
#[tauri::command]
#[specta::specta]
pub async fn apply_general_tolerance(app: AppHandle) -> Result<Reinterpreted, CommandError> {
    with_session(app, |app, session| {
        let mut result = apply_general(session)?;
        result.patched = emit_patched(app, result.patched);
        Ok(result)
    })
    .await
}

/// Sets the shorter leg of an angle (T2.9a) as typed in the unit of its sheet, `null` or empty
/// text to remove it, and reads its requirement text again with it as one undo step. Limits
/// entered by hand stay; the outcome says so. Text that is not a positive number is refused.
#[tauri::command]
#[specta::specta]
pub async fn set_shorter_leg(
    app: AppHandle,
    id: CharId,
    leg: Option<String>,
) -> Result<LegSet, CommandError> {
    with_session(app, move |app, session| {
        let mut result = apply_shorter_leg(session, id, leg.as_deref())?;
        result.patched = emit_patched(app, result.patched);
        Ok(result)
    })
    .await
}

/// The unit a shorter leg typed for characteristic `id` is read in (T2.9a, D-20): the unit of
/// the sheet of its first balloon, else of its first source region, mm without either. The
/// detail panel labels the leg field with it (rule 2, MF F8).
#[tauri::command]
#[specta::specta]
pub async fn shorter_leg_unit(app: AppHandle, id: CharId) -> Result<Unit, CommandError> {
    with_session(app, move |_, session| leg_unit(session, id)).await
}

/// The unit of [`shorter_leg_unit`] in the project open in `session`.
pub fn leg_unit(session: &AppSession, id: CharId) -> Result<Unit, CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let c = project
        .characteristic(id)
        .ok_or_else(|| unknown_characteristic(id))?;
    Ok(dimo_detect::sheet_unit(project, c))
}

/// Lets the user pick a custom tolerance table file and imports it (FR-TOL-07). Rust reads and
/// checks the file; a refused file is reported with its line where known.
#[tauri::command]
#[specta::specta]
pub async fn import_tolerance_table(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<TableImport, CommandError> {
    with_session(app.clone(), |_, session| {
        session.project().map(|_| ()).ok_or(CommandError::NoProject)
    })
    .await?;
    let filter = Filter {
        name: "TOML",
        extensions: &["toml"],
    };
    let Some(path) = dialogs::pick_file(&window, filter, DevOverride::ImportTable).await else {
        return Ok(TableImport::Cancelled);
    };
    with_session(app, move |app, session| {
        let mut result = import(session, &path)?;
        if let TableImport::Imported { patched, .. } = &mut result {
            *patched = emit_patched(app, patched.clone());
        }
        Ok(result)
    })
    .await
}
