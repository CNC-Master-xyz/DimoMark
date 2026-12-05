//! Data model version 5 in the project file (alpha task A.0): profile files and the profile
//! snapshot (FR-SET-01, FR-SET-02), drawing files of added revisions (FR-RVC-01), the journal
//! of the new commands (NFR-REL-01) and the reference checks on load.

#![allow(clippy::unwrap_used)] // Test crate; rust.md allows unwrap in tests.

mod common;

use std::fs;

use dimo_core::{Command, CommandError, Profile, ProfileDecimalRule};
use dimo_io::journal::journal_path;
use dimo_io::profile::{self, ProfileError};
use dimo_io::project::{
    CreateOptions, Layout, PROFILE, PROJECT, ProjectError, ProjectFile, ProjectSession, sha256,
};

fn customer() -> Profile {
    let mut profile = Profile::named("Example customer");
    profile.numbering.lock_on_issue = false;
    profile.balloon.size_mm = 6.5;
    profile.tolerance.default_general = "ISO 2768-mK".into();
    profile.tolerance.decimal_rules = vec![
        ProfileDecimalRule {
            places: 1,
            tol: "0.1".parse().unwrap(),
        },
        ProfileDecimalRule {
            places: 2,
            tol: "0.050".parse().unwrap(),
        },
    ];
    profile.classification.critical_markers = vec!["CC".into()];
    profile.export.templates = vec!["dimo-default".into()];
    profile
}

/// FR-SET-02: a profile is written as deterministic TOML and reads back equal, typed digits
/// of the decimal rules included.
#[test]
fn profiles_round_trip_as_toml() {
    let profile = customer();
    let text = profile::to_toml(&profile).unwrap();
    insta::assert_snapshot!("profile_toml", text);
    assert_eq!(text, profile::to_toml(&profile).unwrap());
    let read = profile::from_toml(&text).unwrap();
    assert_eq!(read, profile);
    assert_eq!(profile::to_toml(&read).unwrap(), text);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("customer.toml");
    profile::save(&path, &profile).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    assert_eq!(profile::load(&path).unwrap(), profile);
    assert!(matches!(
        profile::load(&dir.path().join("missing.toml")),
        Err(ProfileError::Io { .. })
    ));
    let mut invalid = profile;
    invalid.profile.name = String::new();
    assert!(matches!(
        profile::save(&path, &invalid),
        Err(ProfileError::Invalid(_))
    ));
}

/// The form of data model 07: what is left out gets the default, inline tables are read, and
/// what the format does not know is an error.
#[test]
fn hand_written_profiles_are_read_leniently_and_checked() {
    let text = r##"
[profile]
name = "Example customer"

[numbering]
lock_on_issue = false

[balloon]
shape = "circle"
size_mm = 6.5
color = "#0057B8"

[tolerance]
default_general = "ISO 2768-mK"
decimal_rules = [{ places = 1, tol = "0.1" }, { places = 2, tol = "0.050" }]

[classification]
critical_markers = ["CC"]

[export]
templates = ["dimo-default"]
"##;
    assert_eq!(profile::from_toml(text).unwrap(), customer());

    let only_name = profile::from_toml("[profile]\nname = \"Shop\"\n").unwrap();
    assert_eq!(only_name, Profile::named("Shop"));

    let unknown = |text: &str| match profile::from_toml(text) {
        Err(ProfileError::UnknownKey(key)) => key,
        other => panic!("{other:?}"),
    };
    assert_eq!(unknown("[profile]\nname = \"x\"\n[ballon]\n"), "[ballon]");
    assert_eq!(
        unknown("[profile]\nname = \"x\"\n[balloon]\nsize = 7\n"),
        "balloon.size"
    );
    for (text, what) in [
        ("", "no name"),
        ("[profile]\nname = \" x\"\n", "name not trimmed"),
        (
            "[profile]\nname = \"x\"\n[balloon]\nsize_mm = 0\n",
            "size not positive",
        ),
        (
            "[profile]\nname = \"x\"\n[tolerance]\ndecimal_rules = [{ places = 1, tol = \"0\" }]\n",
            "tolerance not positive",
        ),
    ] {
        assert!(
            matches!(profile::from_toml(text), Err(ProfileError::Invalid(_))),
            "{what}"
        );
    }
    for (text, what) in [
        ("[profile\n", "no TOML"),
        ("profile = 1\n", "section is no table"),
        (
            "[profile]\nname = \"x\"\n[balloon]\nsize_mm = \"big\"\n",
            "wrong type",
        ),
        (
            "[profile]\nname = \"x\"\n[numbering]\nstrategy = \"random\"\n",
            "unknown value",
        ),
    ] {
        assert!(
            matches!(profile::from_toml(text), Err(ProfileError::Toml(_))),
            "{what}"
        );
    }
}

/// FR-SET-01: the container holds `profile.toml` while the project has a profile. The file is
/// a copy: `project.json` decides what the project's profile is.
#[test]
fn the_profile_snapshot_follows_the_project() {
    let file = common::sample();
    let snapshot = file.project.profile.clone().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p");
    file.save(&folder, Layout::Folder).unwrap();
    let written = fs::read_to_string(folder.join(PROFILE)).unwrap();
    assert_eq!(profile::from_toml(&written).unwrap(), snapshot);

    // A changed copy does not change the project.
    fs::write(folder.join(PROFILE), "[profile]\nname = \"Other\"\n").unwrap();
    let loaded = ProjectFile::from_folder(&folder).unwrap().file;
    assert_eq!(loaded.project.profile, Some(snapshot));
    loaded.save(&folder, Layout::Folder).unwrap();
    assert_eq!(fs::read_to_string(folder.join(PROFILE)).unwrap(), written);

    // Without a profile the entry goes away, in both layouts.
    let mut plain = loaded;
    plain.project.profile = None;
    plain.save(&folder, Layout::Folder).unwrap();
    assert!(!folder.join(PROFILE).exists());
    let zip = plain.to_zip().unwrap();
    let archive = zip::ZipArchive::new(std::io::Cursor::new(&zip)).unwrap();
    assert!(archive.file_names().all(|name| name != PROFILE));
    assert_eq!(ProjectFile::from_zip(&zip).unwrap().file, plain);
}

fn session_with_edits(dir: &std::path::Path) -> (ProjectSession, dimo_core::FixedEnvironment) {
    let mut env = common::env();
    let mut session = ProjectSession::create(
        common::drawing(&mut env),
        CreateOptions {
            info: common::info(),
            ..CreateOptions::default()
        },
    )
    .unwrap();
    session
        .save_as(&dir.join("part.dimo"), Layout::Zip, &common::owner())
        .unwrap();
    common::edit(&mut session, &mut env);
    session.insert_table(common::TABLE.to_vec());
    common::edit_v2(&mut session, &mut env);
    common::edit_v3(&mut session, &mut env);
    (session, env)
}

/// NFR-REL-01: the commands of data model version 5 are journaled and replayed after a crash,
/// undo and redo included.
#[test]
fn crash_restores_proposals_title_block_imports_and_profile() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("part.dimo");
    let (mut session, mut env) = session_with_edits(dir.path());
    common::edit_v5(&mut session, &mut env);
    session.undo(&mut env).unwrap();
    session.undo(&mut env).unwrap();
    session.redo(&mut env).unwrap();
    let expected = session.project().clone();
    assert_ne!(expected.proposals.len(), 0);
    assert!(
        expected
            .results
            .iter()
            .any(|r| matches!(r.source, dimo_core::ResultSource::Import { .. }))
    );
    drop(session); // crash

    let (mut session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    assert!(report.recovered_entries > 0 && report.discarded_journal.is_none());
    assert_eq!(*session.project(), expected);
    assert_eq!(
        serde_json::to_string(session.project()).unwrap(),
        serde_json::to_string(&expected).unwrap()
    );
    session.save().unwrap();
    assert_eq!(ProjectFile::load(&path).unwrap().file.project, expected);
}

/// FR-RVC-01: a revision is added only with its drawing file, the file is saved with the
/// project, and old revisions keep theirs.
#[test]
fn a_new_revision_needs_its_drawing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("part.dimo");
    let (mut session, mut env) = session_with_edits(dir.path());
    session.save().unwrap();
    let before = session.project().clone();

    let mut document = dimo_core::Document::new(before.clone());
    let hash = sha256(common::DRAWING_B);
    // The script on a bare document shows what the commands are; the session refuses them
    // while it does not hold the file.
    common::edit_v5_revisions(&mut document, &mut env.clone());
    let revision = Box::new(document.project().revisions[1].clone());
    let add = Command::AddRevision {
        revision,
        make_current: true,
    };
    assert_eq!(session.missing_drawing(&add), Some(hash));
    for command in [
        add.clone(),
        Command::Batch {
            commands: vec![Command::UnlockNumbering, add.clone()],
        },
    ] {
        assert!(matches!(
            session.execute(command, &mut env),
            Err(CommandError::MissingDrawing(h)) if h == hash
        ));
    }
    assert_eq!(*session.project(), before);

    assert_eq!(session.insert_drawing(common::DRAWING_B.to_vec()), hash);
    assert_eq!(session.missing_drawing(&add), None);
    session.execute(add, &mut env).unwrap();
    assert_eq!(session.project().revisions.len(), 2);
    session.save().unwrap();
    let loaded = ProjectFile::load(&path).unwrap().file;
    assert_eq!(loaded.project, *session.project());
    assert_eq!(loaded.drawing(&hash), Some(common::DRAWING_B));
    assert_eq!(
        loaded.drawing(&sha256(common::DRAWING)),
        Some(common::DRAWING)
    );

    // Undone and saved: the file leaves the container with its revision.
    session.undo(&mut env).unwrap();
    session.save().unwrap();
    let loaded = ProjectFile::load(&path).unwrap().file;
    assert_eq!(loaded.project.revisions.len(), 1);
    assert_eq!(loaded.drawing(&hash), None);
}

/// The journal carries no drawing files: after a crash between adding a revision and saving,
/// the journal is set aside and the project opens as last saved, not in a state that could not
/// be saved.
#[test]
fn a_journal_with_an_unsaved_revision_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("part.dimo");
    let (mut session, mut env) = session_with_edits(dir.path());
    session.save().unwrap();
    let saved = session.project().clone();
    session.insert_drawing(common::DRAWING_B.to_vec());
    common::edit_v5_revisions(&mut session, &mut env);
    assert_eq!(session.project().revisions.len(), 2);
    assert!(journal_path(&path).exists());
    drop(session); // crash

    let (session, report) = ProjectSession::open(&path, &common::owner()).unwrap();
    let (reason, moved_to) = report.discarded_journal.unwrap();
    assert!(reason.contains("drawing revision"), "{reason}");
    assert!(moved_to.exists());
    assert_eq!(report.recovered_entries, 0);
    assert_eq!(*session.project(), saved);
}

/// A hand edited file must not break the references commands rely on.
#[test]
fn broken_references_do_not_load() {
    let file = common::sample();
    let project = serde_json::to_value(&file.project).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("p");
    file.save(&folder, Layout::Folder).unwrap();
    let other = "00000000-0000-0000-0000-0000000000ff";
    let edits: [fn(&mut serde_json::Value, &str); 7] = [
        |p, other| p["current_revision"] = other.into(),
        |p, other| p["characteristics"][0]["parent"] = other.into(),
        |p, _| p["characteristics"][0]["flag_note"] = p["characteristics"][0]["id"].clone(),
        |p, other| p["proposals"][0]["proposal"]["source"]["sheet"] = other.into(),
        |p, _| p["proposals"][1]["id"] = p["proposals"][0]["id"].clone(),
        |p, other| {
            p["proposals"][0]["proposal"]["flag_note"] =
                serde_json::json!({ "type": "proposal", "id": other });
        },
        |p, _| p["profile"]["profile"]["name"] = "".into(),
    ];
    for (i, edit) in edits.iter().enumerate() {
        let mut broken = project.clone();
        edit(&mut broken, other);
        fs::write(folder.join(PROJECT), serde_json::to_vec(&broken).unwrap()).unwrap();
        let error = ProjectFile::from_folder(&folder).unwrap_err();
        assert!(
            matches!(&error, ProjectError::Json { entry, .. } if entry == PROJECT),
            "case {i}: {error}"
        );
    }
    // A confidence above 1000 permille and an unsorted field list are refused by the types.
    for (i, value) in [
        serde_json::json!({ "overall": 1001, "fields": [] }),
        serde_json::json!({ "overall": 5, "fields": [
            { "field": "unit", "value": 1 }, { "field": "kind", "value": 1 }] }),
    ]
    .into_iter()
    .enumerate()
    {
        let mut broken = project.clone();
        broken["characteristics"][0]["confidence"] = value;
        fs::write(folder.join(PROJECT), serde_json::to_vec(&broken).unwrap()).unwrap();
        assert!(
            ProjectFile::from_folder(&folder).is_err(),
            "confidence case {i}"
        );
    }
}
