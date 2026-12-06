//! Customer profiles behind the IPC commands (FR-SET-01, FR-SET-02): the library of profile
//! files, saving the settings of a project, applying a profile as one undo step, the numbering
//! lock, a general tolerance the tables of this build lack, and the report a profile preselects.
//!
//! The applying tests need PDFium. They skip without it, and fail instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

// Test code (rust.md): unwrap is fine, and the skip message must reach the output.
#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::PathBuf;
use std::sync::Arc;

use dimo_core::{
    Command, InsertPolicy, LockReason, MultiInstance, NumberingStrategy, Profile, ProfileSetting,
    SkipReason,
};
use dimo_desktop::ipc::{CommandError, ProfileReason};
use dimo_desktop::profiles;
use dimo_desktop::report::ReportDocument;
use dimo_desktop::session::AppSession;
use dimo_io::profile_library::ProfileLibrary;
use dimo_pdf::tiles::{TileConfig, TileService};
use dimo_pdf::{PdfEngine, PdfError};
use dimo_tolerance::{TableSet, load_dir};

fn pdfium_required() -> bool {
    std::env::var("CI").is_ok_and(|v| v == "true")
        || std::env::var("DIMO_REQUIRE_PDFIUM").is_ok_and(|v| !v.is_empty() && v != "0")
}

fn service() -> Option<Arc<TileService>> {
    match PdfEngine::start() {
        Ok(engine) => Some(Arc::new(TileService::new(engine, TileConfig::default()))),
        Err(e @ PdfError::LibraryNotFound { .. }) if !pdfium_required() => {
            eprintln!("SKIPPED (PDFium missing): {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn drawing() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("../../../corpus/drawings/test_drawing_1.pdf")
}

fn session(tiles: &Arc<TileService>) -> AppSession {
    let mut session = AppSession::new(None);
    session
        .create_from_drawing(tiles, &drawing(), false)
        .unwrap();
    session
}

fn library() -> (tempfile::TempDir, ProfileLibrary) {
    let dir = tempfile::tempdir().unwrap();
    let library = ProfileLibrary::new(dir.path().join("profiles"));
    (dir, library)
}

/// A profile that differs from the defaults in every part the tests look at.
fn customer() -> Profile {
    let mut profile = Profile::named("Customer A");
    profile.numbering.strategy = NumberingStrategy::View;
    profile.numbering.multi_instance = MultiInstance::SubNumber;
    profile.numbering.insert_when_locked = InsertPolicy::LetterSuffix;
    profile.numbering.lock_on_issue = false;
    profile.balloon.size_mm = 9.0;
    profile.tolerance.default_general = "ISO 2768-mK".into();
    profile.classification.critical_markers = vec!["CC".into()];
    profile.export.templates = vec!["check-sheet".into()];
    profile
}

fn tables_without_geometric() -> TableSet {
    let all = load_dir(
        &PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
            .join("../../../data/tolerances"),
    )
    .unwrap();
    let sizes = all
        .into_iter()
        .filter(|t| t.id() == "iso-2768-1")
        .collect::<Vec<_>>();
    TableSet::new(sizes).unwrap()
}

// FR-SET-01, FR-SET-02: save, list, rename, name clash and a file that cannot be used.
#[test]
fn the_library_lists_saves_and_refuses() {
    let (dir, library) = library();
    let saved = profiles::save(&library, None, &customer()).unwrap();
    assert_eq!(saved.entries.len(), 1);
    assert_eq!(
        saved.entries[0].profile.as_ref().unwrap().profile.name,
        "Customer A"
    );

    // A second profile with the same name, whatever the case, is refused.
    let clash = Profile::named("CUSTOMER a");
    match profiles::save(&library, None, &clash) {
        Err(CommandError::Profile { reason, .. }) => assert_eq!(reason, ProfileReason::NameTaken),
        other => panic!("{other:?}"),
    }

    // A broken file stays in the list with its reason; the good one stays usable.
    std::fs::write(
        dir.path().join("profiles").join("broken.toml"),
        "[numbering]\nstrategi = 'view'\n",
    )
    .unwrap();
    let entries = profiles::entries(&library);
    assert_eq!(entries.len(), 2);
    let broken = entries.iter().find(|e| e.id == "broken").unwrap();
    assert!(broken.profile.is_none());
    assert_eq!(
        broken.problem.as_ref().unwrap().reason,
        ProfileReason::UnknownEntry
    );
    assert!(entries.iter().any(|e| e.profile.is_some()));

    // Editing a profile keeps its entry; the name can change.
    let mut edited = customer();
    edited.profile.name = "Customer B".into();
    let renamed = profiles::save(&library, Some(&saved.id), &edited).unwrap();
    assert_ne!(renamed.id, "");
    assert_eq!(
        profiles::entries(&library)
            .iter()
            .filter(|e| e.profile.is_some())
            .count(),
        1
    );
}

#[test]
fn the_editor_chooses_from_what_this_build_has() {
    let choices = profiles::choices().unwrap();
    assert_eq!(
        choices.templates,
        [
            "check-sheet",
            "inspection-report",
            "first-article",
            "initial-sample"
        ]
    );
    assert!(choices.general.iter().any(|o| o.text == "ISO 2768-mK"));
}

// FR-SET-01: applying sets the settings, keeps a snapshot and is one undo step.
#[test]
fn applying_sets_the_project_and_undoes_in_one_step() {
    let Some(tiles) = service() else { return };
    let (_dir, library) = library();
    let id = profiles::save(&library, None, &customer()).unwrap().id;
    let mut session = session(&tiles);

    let preview = profiles::preview(&session, &library, &id).unwrap();
    assert!(preview.changes.contains(&ProfileSetting::NumberingStrategy));
    assert!(preview.changes.contains(&ProfileSetting::GeneralTolerance));
    assert_eq!(preview.skipped, []);

    let applied = profiles::apply(&mut session, &library, &id).unwrap();
    assert_eq!(applied.preview, preview);
    let project = session.project().unwrap();
    assert_eq!(project.settings.numbering.strategy, NumberingStrategy::View);
    assert_eq!(
        project.settings.numbering.multi_instance,
        MultiInstance::SubNumber
    );
    assert!(!project.lock_on_issue());
    assert_eq!(
        project.settings.tolerance.general.as_ref().unwrap().class,
        "m"
    );
    assert_eq!(project.profile.as_ref().unwrap().profile.name, "Customer A");

    // The Report tab starts with the profile's template (FR-SET-01 templates).
    assert_eq!(
        profiles::report_of_project(&session),
        Some(ReportDocument::CheckSheet)
    );

    session.undo().unwrap();
    let project = session.project().unwrap();
    assert!(project.profile.is_none());
    assert_eq!(
        project.settings.numbering.strategy,
        NumberingStrategy::SheetZone
    );
    assert!(project.settings.tolerance.general.is_none());
    assert_eq!(profiles::report_of_project(&session), None);
}

// D-23 as decided for A.13: a locked numbering keeps strategy and multi-instance policy, the
// rest of the profile applies, and the preview says what was left out.
#[test]
fn locked_numbering_keeps_strategy_and_says_so() {
    let Some(tiles) = service() else { return };
    let (_dir, library) = library();
    let id = profiles::save(&library, None, &customer()).unwrap().id;
    let mut session = session(&tiles);
    session
        .execute(Command::LockNumbering {
            reason: LockReason::Manual,
        })
        .unwrap();

    let applied = profiles::apply(&mut session, &library, &id).unwrap();
    let skipped: Vec<_> = applied
        .preview
        .skipped
        .iter()
        .map(|s| (s.setting, s.reason))
        .collect();
    assert!(skipped.contains(&(
        ProfileSetting::NumberingStrategy,
        SkipReason::NumberingLocked
    )));
    assert!(skipped.contains(&(ProfileSetting::MultiInstance, SkipReason::NumberingLocked)));
    let project = session.project().unwrap();
    assert!(project.is_numbering_locked());
    assert_eq!(
        project.settings.numbering.strategy,
        NumberingStrategy::SheetZone
    );
    assert_eq!(
        project.settings.numbering.multi_instance,
        MultiInstance::Quantity
    );
    // The rest applies.
    assert_eq!(
        project.settings.numbering.insert_when_locked,
        InsertPolicy::LetterSuffix
    );
    assert_eq!(project.profile.as_ref().unwrap().profile.name, "Customer A");
}

// A general tolerance that names a table this build does not have: the profile applies without
// that part and reports it.
#[test]
fn a_missing_table_is_left_out_and_reported() {
    let Some(tiles) = service() else { return };
    let (_dir, library) = library();
    let id = profiles::save(&library, None, &customer()).unwrap().id;
    let mut session = session(&tiles);
    let tables = tables_without_geometric();

    let applied = profiles::apply_with(&mut session, &library, &id, &tables).unwrap();
    assert_eq!(
        applied
            .preview
            .skipped
            .iter()
            .map(|s| (s.setting, s.reason))
            .collect::<Vec<_>>(),
        [(
            ProfileSetting::GeneralGeometric,
            SkipReason::TableUnavailable
        )]
    );
    let project = session.project().unwrap();
    let tolerance = &project.settings.tolerance;
    assert_eq!(tolerance.general.as_ref().unwrap().class, "m");
    assert!(tolerance.general_geometric.is_none());
    assert_eq!(
        project.settings.numbering.strategy,
        NumberingStrategy::View,
        "the rest of the profile still applies"
    );
}

// FR-SET-01: the settings of a project saved as a profile apply to another project the same way.
#[test]
fn saved_settings_come_back_when_applied() {
    let Some(tiles) = service() else { return };
    let (_dir, library) = library();
    let id = profiles::save(&library, None, &customer()).unwrap().id;
    let mut first = session(&tiles);
    profiles::apply(&mut first, &library, &id).unwrap();

    let saved = profiles::save_from_project(
        &first,
        &library,
        "Copy of A",
        ReportDocument::InspectionReport,
    )
    .unwrap();
    assert_eq!(saved.skipped, []);
    let mut second = session(&tiles);
    profiles::apply(&mut second, &library, &saved.id).unwrap();
    let a = first.project().unwrap();
    let b = second.project().unwrap();
    assert_eq!(a.settings, b.settings);
    // The profile lists a template, so the chosen report does not replace it.
    assert_eq!(
        b.profile.as_ref().unwrap().export.templates,
        ["check-sheet"]
    );
}

#[test]
fn without_a_project_nothing_applies() {
    let (_dir, library) = library();
    let id = profiles::save(&library, None, &customer()).unwrap().id;
    let mut session = AppSession::new(None);
    assert!(matches!(
        profiles::apply(&mut session, &library, &id),
        Err(CommandError::NoProject)
    ));
    assert_eq!(profiles::report_of_project(&session), None);
}
