//! Autosave journal and crash recovery (T1.3, NFR-REL-01, D-28).
//!
//! A crash is simulated by dropping the session without saving: nothing runs on drop, so
//! the files on disk are exactly what a killed process leaves behind.

#![allow(clippy::unwrap_used)] // Test crate; rust.md allows unwrap in tests.

mod common;

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use dimo_core::{Command, FixedEnvironment, LockReason, Project, ProjectInfoField};
use dimo_io::journal::{self, journal_path, stale_path};
use dimo_io::project::{CreateOptions, Layout, ProjectFile, ProjectSession};

/// A saved project with a drawing and no characteristics; returns its path.
fn saved_project(dir: &Path, layout: Layout) -> (PathBuf, FixedEnvironment) {
    let mut env = common::env();
    let mut session = ProjectSession::create(
        common::drawing(&mut env),
        CreateOptions {
            info: common::info(),
            ..CreateOptions::default()
        },
    )
    .unwrap();
    let path = dir.join("part.dimo");
    session.save_as(&path, layout, &common::owner()).unwrap();
    (path, env)
}

fn rename(session: &mut ProjectSession, env: &mut FixedEnvironment, name: &str) {
    session
        .execute(
            Command::UpdateProjectInfo {
                values: vec![ProjectInfoField::PartName(name.into())],
            },
            env,
        )
        .unwrap();
}

#[test]
fn crash_after_journal_write_restores_all_commands() {
    for layout in [Layout::Zip, Layout::Folder] {
        let dir = tempfile::tempdir().unwrap();
        let (path, mut env) = saved_project(dir.path(), layout);
        let saved = fs::read(&path).ok();

        let (mut session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
        assert_eq!(report.recovered_entries, 0);
        assert!(
            session.journal_path().is_none(),
            "no journal without changes"
        );

        // Every command, undo and redo journals itself.
        common::edit(&mut session, &mut env);
        let written = session.audit().len();
        assert!(written >= 8, "{written}");
        assert_eq!(session.flush_journal().unwrap(), 0, "nothing left to write");
        session.undo(&mut env).unwrap();
        session.undo(&mut env).unwrap();
        session.redo(&mut env).unwrap();
        let expected: Project = session.project().clone();
        let expected_audit = session.audit().to_vec();
        assert!(journal_path(&path).exists());
        drop(session); // crash

        assert_eq!(fs::read(&path).ok(), saved, "the project file is untouched");
        let (session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
        assert_eq!(report.recovered_entries, written + 3);
        assert!(!report.dropped_incomplete_line);
        assert_eq!(*session.project(), expected, "{layout:?}");
        assert_eq!(session.audit(), expected_audit.as_slice());
        assert!(session.is_modified());
    }
}

/// T3.1: the changes of data model version 3 (samples, results, result types, report info,
/// revision label, issued report, deletes with results) are journaled and replayed, including
/// undo of a delete that took results with it (NFR-REL-01).
#[test]
fn crash_restores_samples_results_and_report_data() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);
    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    common::edit(&mut session, &mut env);
    // The session refuses settings that list a table it does not hold (M2 decision 4).
    session.insert_table(common::TABLE.to_vec());
    common::edit_v2(&mut session, &mut env);
    common::edit_v3(&mut session, &mut env);
    let first = session.project().characteristics[0].id;
    session
        .execute(
            Command::DeleteCharacteristics { ids: vec![first] },
            &mut env,
        )
        .unwrap();
    session.undo(&mut env).unwrap();
    session.redo(&mut env).unwrap();
    session.undo(&mut env).unwrap();
    let expected: Project = session.project().clone();
    assert_eq!(expected.samples.len(), 3);
    assert!(!expected.results.is_empty() && !expected.issued_reports.is_empty());
    drop(session); // crash

    let (session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert!(report.recovered_entries > 0);
    assert_eq!(*session.project(), expected);
    assert_eq!(
        serde_json::to_string(session.project()).unwrap(),
        serde_json::to_string(&expected).unwrap(),
        "replay keeps the typed digits and the result order"
    );
}

#[test]
fn recovery_survives_repeated_crashes_and_save_compacts() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);

    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    rename(&mut session, &mut env, "first");
    drop(session); // crash

    let (mut session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(report.recovered_entries, 1);
    rename(&mut session, &mut env, "second");
    drop(session); // crash again

    let (mut session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(report.recovered_entries, 2);
    assert_eq!(session.project().info.part_name, "second");

    session.save().unwrap();
    assert!(!journal_path(&path).exists(), "save deletes the journal");
    assert!(!session.is_modified());
    let loaded = ProjectFile::load(&path).unwrap().file;
    assert_eq!(loaded.project, *session.project());
    assert_eq!(
        loaded.audit.len(),
        2,
        "recovered entries are in the audit log"
    );
    drop(session); // releases the lock

    let (session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(report.recovered_entries, 0);
    assert_eq!(session.project().info.part_name, "second");
}

#[test]
fn an_incomplete_last_line_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);
    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    rename(&mut session, &mut env, "kept");
    drop(session);

    // The crash hit in the middle of the next append.
    let mut file = OpenOptions::new()
        .append(true)
        .open(journal_path(&path))
        .unwrap();
    file.write_all(br#"{"timestamp":"2026-03-01T09:00:00Z","us"#)
        .unwrap();
    drop(file);

    let (mut session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(report.recovered_entries, 1);
    assert!(report.dropped_incomplete_line);
    assert_eq!(session.project().info.part_name, "kept");

    // Appending continues after the cut, so the next recovery reads every line.
    rename(&mut session, &mut env, "later");
    drop(session);
    let (session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(report.recovered_entries, 2);
    assert!(!report.dropped_incomplete_line);
    assert_eq!(session.project().info.part_name, "later");
}

#[test]
fn a_journal_for_another_state_is_moved_aside() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);
    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    rename(&mut session, &mut env, "lost");
    drop(session);

    // The project file changed behind the journal's back (for example replaced by a copy).
    let mut other = ProjectFile::load(&path).unwrap().file;
    other.project.info.customer = "someone else".into();
    other.save(&path, Layout::Zip).unwrap();

    let (session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(report.recovered_entries, 0);
    let (reason, moved_to) = report.discarded_journal.unwrap();
    assert!(reason.contains("another state"), "{reason}");
    assert_eq!(moved_to, stale_path(&journal_path(&path)));
    assert!(moved_to.exists());
    assert!(!journal_path(&path).exists());
    assert_eq!(session.project().info.customer, "someone else");
    assert_eq!(session.project().info.part_name, "Bracket");
}

#[test]
fn entries_that_do_not_apply_are_never_half_replayed() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);
    let base = ProjectFile::load(&path).unwrap().file.project;

    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    rename(&mut session, &mut env, "one");
    let mut journal = OpenOptions::new()
        .append(true)
        .open(journal_path(&path))
        .unwrap();
    drop(session);
    // A second copy of the same entry cannot apply: its "before" state no longer matches.
    let lines = fs::read_to_string(journal_path(&path)).unwrap();
    let entry = lines.lines().nth(1).unwrap();
    writeln!(journal, "{entry}").unwrap();
    drop(journal);

    let mut project = base.clone();
    let recovery = journal::recover(&journal_path(&path), &mut project).unwrap();
    assert!(matches!(recovery, journal::Recovery::Discarded { .. }));
    assert_eq!(project, base, "nothing was applied");
}

#[test]
fn save_as_moves_the_project_and_drops_the_old_journal() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);
    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    session
        .execute(
            Command::LockNumbering {
                reason: LockReason::Manual,
            },
            &mut env,
        )
        .unwrap();
    assert!(journal_path(&path).exists());

    let copy = dir.path().join("copy");
    session
        .save_as(&copy, Layout::Folder, &common::owner())
        .unwrap();
    assert!(!journal_path(&path).exists());
    assert_eq!(
        session.location().unwrap(),
        (copy.as_path(), Layout::Folder)
    );
    assert!(
        ProjectFile::load(&copy)
            .unwrap()
            .file
            .project
            .is_numbering_locked()
    );
    assert!(
        !ProjectFile::load(&path)
            .unwrap()
            .file
            .project
            .is_numbering_locked()
    );
}

#[test]
fn closing_without_saving_discards_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);
    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    rename(&mut session, &mut env, "unwanted");
    session.discard_journal().unwrap();
    drop(session);
    let (session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(report, dimo_io::project::OpenReport::default());
    assert_eq!(session.project().info.part_name, "Bracket");
}

#[test]
fn unsaved_projects_keep_entries_in_the_audit_log() {
    let mut env = common::env();
    let mut session = ProjectSession::create(
        common::drawing(&mut env),
        CreateOptions {
            info: common::info(),
            ..CreateOptions::default()
        },
    )
    .unwrap();
    rename(&mut session, &mut env, "draft");
    assert_eq!(
        session.flush_journal().unwrap(),
        0,
        "the command moved its entry"
    );
    assert!(session.journal_error().is_none());
    assert!(session.journal_path().is_none());
    assert_eq!(session.audit().len(), 1);
    assert!(matches!(
        session.save(),
        Err(dimo_io::project::ProjectError::NoPath)
    ));
}

#[test]
fn modified_follows_the_audit_log_not_the_clock() {
    let mut env = common::env();
    let mut session = ProjectSession::create(
        common::drawing(&mut env),
        CreateOptions {
            info: common::info(),
            ..CreateOptions::default()
        },
    )
    .unwrap();
    assert_eq!(session.modified().as_str(), "2026-03-01T08:00:00Z");
    assert!(session.current_drawing().is_some_and(|d| !d.is_empty()));
    common::at(&mut env, "2026-03-02T09:30:00Z");
    rename(&mut session, &mut env, "draft");
    assert_eq!(session.modified().as_str(), "2026-03-02T09:30:00Z");
}

/// Settings that list the shop table of `common::TABLE`, stored under `hash`.
fn with_table(session: &ProjectSession, hash: dimo_core::Sha256Hex) -> Command {
    let mut settings = session.project().settings.tolerance.clone();
    settings.custom_tables = vec![dimo_core::CustomTable {
        table: dimo_core::TableRef {
            id: "shop-table".into(),
            version: 1,
        },
        sha256: hash,
    }];
    Command::SetToleranceSettings { settings }
}

// T2.8, M2 decision 4: a custom table imported after the last save survives a crash. The
// journal holds the table file, so the replayed settings never name a missing table.
#[test]
fn a_table_imported_before_a_crash_is_kept() {
    for layout in [Layout::Zip, Layout::Folder] {
        let dir = tempfile::tempdir().unwrap();
        let (path, mut env) = saved_project(dir.path(), layout);
        let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
        let hash = session.insert_table(common::TABLE.to_vec());
        let command = with_table(&session, hash);
        assert_eq!(session.missing_table(&command), None);
        session.execute(command, &mut env).unwrap();
        // Undo and redo after the table line: the table is written once.
        session.undo(&mut env).unwrap();
        session.redo(&mut env).unwrap();
        let expected = session.project().clone();
        drop(session); // crash

        let journal = fs::read_to_string(journal_path(&path)).unwrap();
        assert_eq!(
            journal.matches(r#"{"table":{"sha256""#).count(),
            1,
            "{layout:?}"
        );
        let (mut session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
        assert_eq!(report.recovered_entries, 3);
        assert_eq!(*session.project(), expected);
        assert_eq!(session.table(&hash), Some(common::TABLE));
        // Another crash after more changes still has the table.
        rename(&mut session, &mut env, "after");
        drop(session);
        let (mut session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
        assert_eq!(report.recovered_entries, 4);
        assert_eq!(session.table(&hash), Some(common::TABLE));
        session.save().unwrap();
        let saved = ProjectFile::load(&path).unwrap().file;
        assert_eq!(saved.table(&hash), Some(common::TABLE), "{layout:?}");
    }
}

// The same for a project that was never saved: the table goes into the autosave journal.
#[test]
fn a_table_of_an_unsaved_project_survives_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let mut env = common::env();
    let base = dimo_io::autosave::base_path(dir.path(), "t");
    let mut session = ProjectSession::create(
        common::drawing(&mut env),
        CreateOptions {
            info: common::info(),
            autosave_base: Some(base.clone()),
            ..CreateOptions::default()
        },
    )
    .unwrap();
    let hash = session.insert_table(common::TABLE.to_vec());
    let command = with_table(&session, hash);
    session.execute(command, &mut env).unwrap();
    drop(session); // crash

    let (mut session, report) = ProjectSession::open_autosaved(&base, &common::owner()).unwrap();
    assert_eq!(report.recovered_entries, 1);
    assert_eq!(session.table(&hash), Some(common::TABLE));
    let target = dir.path().join("saved.dimo");
    session
        .save_as(&target, Layout::Zip, &common::owner())
        .unwrap();
    assert_eq!(
        ProjectFile::load(&target).unwrap().file.table(&hash),
        Some(common::TABLE)
    );
}

// A damaged table line makes the journal unusable rather than replaying settings without it.
#[test]
fn a_damaged_table_line_sets_the_journal_aside() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);
    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    let hash = session.insert_table(common::TABLE.to_vec());
    let command = with_table(&session, hash);
    session.execute(command, &mut env).unwrap();
    drop(session);
    let journal = fs::read_to_string(journal_path(&path)).unwrap();
    fs::write(
        journal_path(&path),
        journal.replace("Shop general tolerances", "Changed"),
    )
    .unwrap();
    let (_, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    let (reason, _) = report.discarded_journal.unwrap();
    assert!(reason.contains("damaged table"), "{reason}");
}

// MF D.1: the session journals every change itself, also undo and redo. Nobody calls
// `flush_journal` here, and the crash still loses nothing (NFR-REL-01).
#[test]
fn execute_undo_and_redo_journal_themselves() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);
    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(session.change_stamp(), 0);
    rename(&mut session, &mut env, "one");
    rename(&mut session, &mut env, "two");
    session.undo(&mut env).unwrap();
    assert_eq!(session.change_stamp(), 3, "one per change");
    assert!(session.journal_error().is_none());
    let expected = session.project().clone();
    drop(session); // crash

    let (mut session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(report.recovered_entries, 3);
    assert_eq!(*session.project(), expected);
    assert_eq!(session.project().info.part_name, "one");
    session.redo(&mut env).unwrap_err(); // the undo history does not survive a crash
    assert_eq!(session.change_stamp(), 0, "a refused redo is no change");
}

// MF D.1: the session holds the project lock (T1.5). A second session on the same file is
// refused until the first is dropped, and "save as" moves the lock to the new file.
#[test]
fn the_session_holds_the_project_lock() {
    use dimo_io::lock::lock_path;
    use dimo_io::project::ProjectError;

    let dir = tempfile::tempdir().unwrap();
    let (path, _) = saved_project(dir.path(), Layout::Zip);
    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert!(lock_path(&path).exists());
    assert!(matches!(
        ProjectSession::open(&path, &common::owner()),
        Err(ProjectError::InUse { .. })
    ));

    let copy = dir.path().join("copy.dimo");
    session
        .save_as(&copy, Layout::Zip, &common::owner())
        .unwrap();
    assert!(lock_path(&copy).exists());
    assert!(!lock_path(&path).exists(), "the old file is free again");
    let (other, _) = ProjectSession::open(&path, &common::owner()).unwrap();
    // Saving again to its own file needs no second lock.
    session
        .save_as(&copy, Layout::Zip, &common::owner())
        .unwrap();
    // A file another session holds is refused, and the session keeps its own file.
    assert!(matches!(
        session.save_as(&path, Layout::Zip, &common::owner()),
        Err(ProjectError::InUse { .. })
    ));
    assert_eq!(session.location().unwrap().0, copy.as_path());
    drop(other);
    drop(session);
    assert!(!lock_path(&copy).exists());
}

// MF D.1, NFR-REL-01, D-28: a journal that cannot be written does not undo the change. The
// session keeps the error, the entries stay pending, and the next `autosave` writes them all.
#[test]
fn a_failed_journal_write_keeps_the_change_and_is_retried() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut env) = saved_project(dir.path(), Layout::Zip);
    let (mut session, _) = ProjectSession::open(&path, &common::owner()).unwrap();

    // A folder that is not empty where the journal file goes.
    let blocked = journal_path(&path);
    fs::create_dir(&blocked).unwrap();
    fs::write(blocked.join("blocker"), b"x").unwrap();

    common::at(&mut env, "2026-03-02T09:30:00Z");
    rename(&mut session, &mut env, "one");
    assert!(session.journal_error().is_some(), "execute reports it");
    assert_eq!(session.project().info.part_name, "one", "the change stays");
    rename(&mut session, &mut env, "two");
    session.undo(&mut env).unwrap();
    assert!(session.journal_error().is_some(), "undo reports it");
    assert_eq!(session.change_stamp(), 3);
    assert!(session.audit().is_empty(), "nothing moved to the audit log");
    // Pending in the document, not yet flushed: still the time of the last change.
    assert_eq!(session.modified().as_str(), "2026-03-02T09:30:00Z");
    session.autosave();
    assert!(session.journal_error().is_some(), "still blocked");

    fs::remove_dir_all(&blocked).unwrap();
    session.autosave();
    assert!(session.journal_error().is_none(), "the retry worked");
    assert_eq!(session.audit().len(), 3);
    let expected = session.project().clone();
    drop(session); // crash

    let (session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert_eq!(report.recovered_entries, 3);
    assert_eq!(*session.project(), expected);
}
