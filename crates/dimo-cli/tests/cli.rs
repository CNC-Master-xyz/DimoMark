//! The command line tool end to end (FR-AUT-01, FR-AUT-02, FR-EXP-11): `new`, `list`,
//! `export`, `report`, `detect` and `batch` driven as a process on the corpus drawing and on a
//! synthetic drawing, exit codes, JSON output and byte identical repeated runs.
//!
//! The commands that read a drawing need PDFium. Without it the tests skip, and fail instead
//! with `CI=true` or `DIMO_REQUIRE_PDFIUM=1`.

// Test code (rust.md): unwrap and expect are fine, and the skip message must reach the output.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use dimo_core::decimal::parse_decimal;
use dimo_core::{
    CharacteristicKind, Command as Cmd, FieldValue, FixedEnvironment, Point, Profile, Timestamp,
    Unit,
};
use dimo_io::lock::LockOwner;
use dimo_io::project::ProjectSession;
use dimo_pdf::{PdfEngine, PdfError};
use serde_json::Value;

/// The time written into projects: 2026-10-09T14:03:21Z.
const EPOCH: &str = "1791554601";

fn pdfium_required() -> bool {
    std::env::var("CI").is_ok_and(|v| v == "true")
        || std::env::var("DIMO_REQUIRE_PDFIUM").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// True if PDFium is there; false (skip) without it unless it is required.
fn pdfium() -> bool {
    match PdfEngine::start() {
        Ok(_) => true,
        Err(e @ PdfError::LibraryNotFound { .. }) if !pdfium_required() => {
            eprintln!("SKIPPED (PDFium missing): {e}");
            false
        }
        Err(e) => panic!("{e}"),
    }
}

/// What a run of the tool printed.
struct Run {
    code: i32,
    stdout: Vec<u8>,
    stderr: String,
}

impl Run {
    fn text(&self) -> String {
        String::from_utf8(self.stdout.clone()).unwrap()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.stdout).unwrap()
    }
}

fn dimo(args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_dimo-cli"))
        .args(args)
        .env("SOURCE_DATE_EPOCH", EPOCH)
        .env("USERNAME", "tester")
        .env("USER", "tester")
        .output()
        .unwrap();
    Run {
        code: out.status.code().unwrap(),
        stdout: out.stdout,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn corpus_drawing() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/drawings/test_drawing_1.pdf")
}

/// A synthetic drawing with a frame, zone labels and a title block, written to `dir`.
fn synthetic_drawing(dir: &Path) -> PathBuf {
    let drawing = dimo_synth::generate_with(
        3,
        6,
        dimo_synth::Options {
            layout: true,
            ..Default::default()
        },
    )
    .unwrap();
    let path = dir.join(format!("{}.pdf", drawing.name));
    fs::write(&path, drawing.pdf).unwrap();
    path
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// A project of `drawing` made by the tool, with `count` characteristics added in the way the
/// app does (commands on a session), saved in place.
fn project_with_characteristics(dir: &Path, drawing: &Path, count: usize) -> PathBuf {
    let project = dir.join("part.dimo");
    let made = dimo(&[
        "new",
        s(drawing),
        "-o",
        s(&project),
        "--general",
        "ISO 2768-mK",
    ]);
    assert_eq!(made.code, 0, "{}", made.stderr);
    let owner = LockOwner {
        user: "tester".into(),
        pid: 1,
        since: Timestamp::parse("2026-10-09T14:03:21Z").unwrap(),
    };
    let (mut session, _) = ProjectSession::open(&project, &owner).unwrap();
    let mut env = FixedEnvironment::new();
    for _ in 0..1000 {
        dimo_core::Environment::new_uuid(&mut env);
    }
    let sheet = session.project().current_revision().unwrap().sheets[0].id;
    for i in 0..count {
        let x = 100.0 + 60.0 * f64::from(u32::try_from(i).unwrap());
        let nominal = format!("{}.5", 10 + i);
        session
            .execute(
                Cmd::AddCharacteristic {
                    sheet,
                    position: Point { x, y: 200.0 },
                    anchor: Point { x, y: 230.0 },
                    region: None,
                    values: vec![
                        FieldValue::Kind(CharacteristicKind::Linear),
                        FieldValue::RequirementText(format!("{nominal} +0.1/-0.2")),
                        FieldValue::Nominal(parse_decimal(&nominal).into()),
                        FieldValue::Unit(Some(Unit::Mm)),
                        FieldValue::UpperDev(parse_decimal("0.1").into()),
                        FieldValue::LowerDev(parse_decimal("-0.2").into()),
                    ],
                    insert_after: None,
                },
                &mut env,
            )
            .unwrap();
    }
    session.save().unwrap();
    project
}

#[test]
fn new_makes_the_same_project_twice() {
    if !pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let drawing = synthetic_drawing(dir.path());
    let (a, b) = (dir.path().join("a.dimo"), dir.path().join("b.dimo"));
    for out in [&a, &b] {
        let run = dimo(&["new", s(&drawing), "-o", s(out), "--json"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        let report = run.json();
        assert_eq!(report["sheets"], 1);
        assert_eq!(report["drawing"], "synth_layout_3.pdf");
        assert_eq!(report["sha256"].as_str().unwrap().len(), 64);
    }
    assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
    assert!(
        !dir.path().join("a.dimo.lock").exists(),
        "the lock is released"
    );

    // The text form, and no replacing without --force.
    let again = dimo(&["new", s(&drawing), "-o", s(&a)]);
    assert_eq!(again.code, 2);
    assert!(again.stderr.contains("--force"), "{}", again.stderr);
    let forced = dimo(&["new", s(&drawing), "-o", s(&a), "--force"]);
    assert_eq!(forced.code, 0, "{}", forced.stderr);
    assert!(forced.text().starts_with("created "), "{}", forced.text());
}

#[test]
fn new_applies_the_general_tolerance_the_unit_and_a_profile() {
    if !pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let drawing = corpus_drawing();
    let project = dir.path().join("p.dimo");
    let run = dimo(&[
        "new",
        s(&drawing),
        "-o",
        s(&project),
        "--general",
        "ISO 2768-mK",
        "--unit",
        "in",
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let loaded = dimo_io::project::ProjectFile::load(&project).unwrap().file;
    let settings = &loaded.project.settings.tolerance;
    assert_eq!(settings.general.as_ref().unwrap().class, "m");
    assert_eq!(settings.general_geometric.as_ref().unwrap().class, "K");
    assert!(
        loaded.project.current_revision().unwrap().sheets[0].unit == Unit::In,
        "unit"
    );

    // A profile gives the general tolerance, unless the command line names one.
    let mut profile = Profile::named("Customer A");
    profile.tolerance.default_general = "ISO 2768-fH".into();
    let profile_file = dir.path().join("customer-a.toml");
    dimo_io::profile::save(&profile_file, &profile).unwrap();
    for (extra, class) in [(vec![], "f"), (vec!["--general", "ISO 2768-c"], "c")] {
        let out = dir.path().join(format!("with-profile-{class}.dimo"));
        let mut args = vec![
            "new",
            s(&drawing),
            "-o",
            s(&out),
            "--profile",
            s(&profile_file),
        ];
        args.extend(extra);
        let run = dimo(&args);
        assert_eq!(run.code, 0, "{}", run.stderr);
        let loaded = dimo_io::project::ProjectFile::load(&out).unwrap().file;
        assert_eq!(
            loaded.project.profile.as_ref().unwrap().profile.name,
            "Customer A"
        );
        assert_eq!(
            loaded
                .project
                .settings
                .tolerance
                .general
                .as_ref()
                .unwrap()
                .class,
            class
        );
    }

    // Bad values are usage errors.
    let bad = dimo(&[
        "new",
        s(&drawing),
        "-o",
        s(&project),
        "--force",
        "--general",
        "DIN 7168",
    ]);
    assert_eq!(bad.code, 2);
    let missing = dimo(&[
        "new",
        s(&dir.path().join("none.pdf")),
        "-o",
        s(&project),
        "--force",
    ]);
    assert_eq!(missing.code, 2, "{}", missing.stderr);
    let not_a_unit = dimo(&["new", s(&drawing), "-o", s(&project), "--unit", "ft"]);
    assert_eq!(not_a_unit.code, 2);
}

#[test]
fn list_prints_a_table_csv_and_json() {
    if !pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = project_with_characteristics(dir.path(), &synthetic_drawing(dir.path()), 3);

    let table = dimo(&["list", s(&project)]);
    assert_eq!(table.code, 0, "{}", table.stderr);
    let text = table.text();
    assert!(text.starts_with("No  Kind"), "{text}");
    assert!(text.contains("10.5 +0.1/-0.2"), "{text}");
    assert_eq!(text.lines().count(), 4, "{text}");

    let csv = dimo(&["list", s(&project), "--csv", "--language", "de"]);
    assert!(
        csv.text().starts_with("Nr,Art,Anforderung"),
        "{}",
        csv.text()
    );

    let json = dimo(&["list", s(&project), "--json"]);
    let list = json.json();
    assert_eq!(list["format"], "dimo.characteristics");
    assert_eq!(list["format_version"], 1);
    assert_eq!(list["drawing"]["file_name"], "synth_layout_3.pdf");
    let rows = list["characteristics"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["number"], "1");
    assert_eq!(rows[0]["nominal"], "10.5");
    assert_eq!(rows[0]["upper_limit"], "10.6");
    assert_eq!(rows[0]["lower_limit"], "10.3");
    assert_eq!(rows[0]["unit"], "mm");
    assert_eq!(rows[0]["sheet"], 1);

    let conflict = dimo(&["list", s(&project), "--json", "--csv"]);
    assert_eq!(conflict.code, 2);
    let missing = dimo(&["list", s(&dir.path().join("none.dimo"))]);
    assert_eq!(missing.code, 2);
    assert!(missing.stderr.starts_with("error: "), "{}", missing.stderr);
}

#[test]
fn export_writes_several_files_that_do_not_change_between_runs() {
    if !pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = project_with_characteristics(dir.path(), &synthetic_drawing(dir.path()), 4);
    let before = fs::read(&project).unwrap();

    let mut runs = Vec::new();
    for name in ["one", "two"] {
        let out = dir.path().join(name);
        fs::create_dir(&out).unwrap();
        let paths: Vec<PathBuf> = ["part.pdf", "part.csv", "part.xlsx", "part.json"]
            .iter()
            .map(|n| out.join(n))
            .collect();
        let run = dimo(&[
            "export",
            s(&project),
            "--ballooned-pdf",
            s(&paths[0]),
            "--csv",
            s(&paths[1]),
            "--xlsx",
            s(&paths[2]),
            "--json",
            s(&paths[3]),
        ]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert_eq!(run.text().lines().count(), 4, "{}", run.text());
        runs.push(
            paths
                .iter()
                .map(|p| fs::read(p).unwrap())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(runs[0], runs[1], "two runs, same bytes");
    assert!(runs[0][0].starts_with(b"%PDF-"));
    assert!(runs[0][1].starts_with(b"No,Kind"));
    assert_eq!(&runs[0][2][..2], b"PK");
    let list: Value = serde_json::from_slice(&runs[0][3]).unwrap();
    assert_eq!(list["characteristics"].as_array().unwrap().len(), 4);
    assert_eq!(
        fs::read(&project).unwrap(),
        before,
        "the project is not changed"
    );

    // The same bytes as `list` and as the older `--format` form.
    let listed = dimo(&["list", s(&project), "--json"]);
    assert_eq!(listed.stdout, runs[0][3]);
    let old = dir.path().join("old.json");
    let run = dimo(&["export", s(&project), "--format", "json", "-o", s(&old)]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(fs::read(&old).unwrap(), runs[0][3]);
}

#[test]
fn export_errors_have_exit_codes() {
    if !pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = project_with_characteristics(dir.path(), &synthetic_drawing(dir.path()), 1);
    let nowhere = dir.path().join("no-such-folder").join("part.csv");
    let no_folder = dimo(&["export", s(&project), "--csv", s(&nowhere)]);
    assert_eq!(no_folder.code, 2);
    assert!(
        no_folder.stderr.contains("does not exist"),
        "{}",
        no_folder.stderr
    );

    let nothing = dimo(&["export", s(&project)]);
    assert_eq!(nothing.code, 2);
    assert!(
        nothing.stderr.contains("nothing to export"),
        "{}",
        nothing.stderr
    );

    let no_project = dimo(&[
        "export",
        s(&dir.path().join("none.dimo")),
        "--json",
        s(&dir.path().join("a.json")),
    ]);
    assert_eq!(no_project.code, 2);

    // An output that cannot be written fails alone; the others are written (exit code 1).
    let blocked = dir.path().join("blocked");
    fs::create_dir(&blocked).unwrap();
    let good = dir.path().join("good.json");
    let partial = dimo(&[
        "export",
        s(&project),
        "--csv",
        s(&blocked),
        "--json",
        s(&good),
    ]);
    assert_eq!(partial.code, 1, "{}", partial.stderr);
    assert!(good.exists());
    assert!(partial.stderr.contains("error:"), "{}", partial.stderr);
}

/// FR-EXP-07, FR-EXP-08: `--template-set` takes a template folder or a pack, gives the same
/// bytes for both and says what is wrong with a set that cannot be used.
#[test]
fn reports_render_with_a_template_set_of_the_user() {
    if !pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = project_with_characteristics(dir.path(), &synthetic_drawing(dir.path()), 3);
    let bundled = dimo_report::TemplateSet::bundled("dimo-default").unwrap();
    let folder = dir.path().join("acme-copy");
    for (path, bytes) in bundled.files() {
        let target = folder.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        let bytes = if path == "template.toml" {
            String::from_utf8(bytes.clone())
                .unwrap()
                .replace("id = \"dimo-default\"", "id = \"acme-copy\"")
                .into_bytes()
        } else {
            bytes.clone()
        };
        fs::write(target, bytes).unwrap();
    }
    let set = dimo_report::library::load_path(&folder).unwrap();
    let pack = dir.path().join("acme-copy.dimopack");
    fs::write(&pack, dimo_report::pack::write_pack(&[&set]).unwrap()).unwrap();

    let render = |template_set: &Path, name: &str| {
        let out = dir.path().join(name);
        let run = dimo(&[
            "report",
            s(&project),
            "--template",
            "inspection-report",
            "--template-set",
            s(template_set),
            "--date",
            "2026-10-13",
            "-o",
            s(&out),
        ]);
        (run.code, run.stderr, fs::read(&out).ok())
    };
    let (code, stderr, from_folder) = render(&folder, "a.pdf");
    assert_eq!(code, 0, "{stderr}");
    let (code, stderr, from_pack) = render(&pack, "b.pdf");
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(from_folder, from_pack);
    assert!(from_folder.is_some_and(|bytes| bytes.starts_with(b"%PDF")));

    // A set with its own Typst file changes the output, so the set is really used (FR-EXP-07).
    let own = dir.path().join("heading-set");
    fs::create_dir_all(&own).unwrap();
    fs::write(
        own.join("template.toml"),
        "id = \"heading-set\"\nversion = 1\n[[documents]]\nname = \"inspection-report\"\nmain = \"main.typ\"\n",
    )
    .unwrap();
    fs::write(own.join("main.typ"), "= Acme inspection form").unwrap();
    let (code, stderr, own_pdf) = render(&own, "e.pdf");
    assert_eq!(code, 0, "{stderr}");
    let plain = dir.path().join("plain.pdf");
    let run = dimo(&[
        "report",
        s(&project),
        "--template",
        "inspection-report",
        "--date",
        "2026-10-13",
        "-o",
        s(&plain),
    ]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_ne!(own_pdf, fs::read(&plain).ok());

    // A set that cannot be used is a usage error that names the problem.
    fs::write(folder.join("template.toml"), "id = \n").unwrap();
    let (code, stderr, written) = render(&folder, "c.pdf");
    assert_eq!(code, 2);
    assert!(stderr.contains("template.toml"), "{stderr}");
    assert!(written.is_none());
    let (code, _, _) = render(&dir.path().join("missing"), "d.pdf");
    assert_eq!(code, 2);
}

#[test]
fn reports_need_a_date_and_render_the_same_bytes_twice() {
    if !pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = project_with_characteristics(dir.path(), &synthetic_drawing(dir.path()), 3);
    let out = dir.path().join("report.pdf");

    let undated = dimo(&[
        "report",
        s(&project),
        "--template",
        "check-sheet",
        "-o",
        s(&out),
    ]);
    assert_eq!(undated.code, 2);
    assert!(undated.stderr.contains("--date"), "{}", undated.stderr);
    let bad_date = dimo(&[
        "report",
        s(&project),
        "--template",
        "check-sheet",
        "--date",
        "13.10.2026",
        "-o",
        s(&out),
    ]);
    assert_eq!(bad_date.code, 2);

    for (template, format, language) in [
        ("check-sheet", "pdf", "en"),
        ("inspection-report", "pdf", "de"),
        ("check-sheet", "xlsx", "en"),
        ("inspection-report", "xlsx", "de"),
        ("first-article", "pdf", "en"),
        ("initial-sample", "xlsx", "de"),
    ] {
        let mut files = Vec::new();
        for n in 0..2 {
            let file = dir
                .path()
                .join(format!("{template}-{language}-{n}.{format}"));
            let run = dimo(&[
                "report",
                s(&project),
                "--template",
                template,
                "--format",
                format,
                "--language",
                language,
                "--date",
                "2026-10-13",
                "-o",
                s(&file),
            ]);
            assert_eq!(run.code, 0, "{template} {format}: {}", run.stderr);
            files.push(fs::read(&file).unwrap());
        }
        assert_eq!(files[0], files[1], "{template} {format}");
        assert!(files[0].len() > 1000);
    }
    // Not issued: the project is not touched.
    let (after, _) = ProjectSession::open(
        &project,
        &LockOwner {
            user: "tester".into(),
            pid: 1,
            since: Timestamp::parse("2026-10-09T14:03:21Z").unwrap(),
        },
    )
    .unwrap();
    assert_eq!(after.project().issued_reports.len(), 0);
}

#[test]
#[allow(clippy::too_many_lines, reason = "one scenario, read top to bottom")]
fn detect_stores_pending_proposals_in_a_project() {
    if !pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let drawing = synthetic_drawing(dir.path());
    let project = project_with_characteristics(dir.path(), &drawing, 1);

    let from_drawing = dimo(&["detect", s(&drawing), "--json"]);
    assert_eq!(from_drawing.code, 0, "{}", from_drawing.stderr);
    let report = from_drawing.json();
    assert_eq!(report["format"], "dimo.detect");
    assert_eq!(report["format_version"], 1);
    assert_eq!(report["source"]["kind"], "drawing");
    assert_eq!(report["detection"], "sheet");
    assert_eq!(report["stored"], 0);
    assert!(report["links"].is_array());
    let sheet = &report["sheets"][0];
    assert_eq!(sheet["sheet"], 1);
    assert_eq!(sheet["layout"]["kind"], "vector_text");
    assert!(sheet["layout"]["frame"].is_object());
    assert!(sheet["layout"]["zone_grid"].is_object());
    assert!(
        sheet["layout"]["title_block"]["fields"]
            .as_array()
            .is_some_and(|f| !f.is_empty())
    );
    // The six callouts of the synthetic sheet, and what the title block states.
    let proposals = sheet["proposals"].as_array().unwrap();
    assert!(proposals.len() >= 6, "{report}");
    assert!(proposals.iter().all(|p| p["origin"] == "auto_detect"));
    assert_eq!(
        dimo(&["detect", s(&drawing), "--json"]).stdout,
        from_drawing.stdout,
        "the same drawing gives the same report"
    );

    let text = dimo(&["detect", s(&drawing)]);
    for line in [
        "detection: sheet",
        "sheet 1 (vector_text): frame yes",
        "proposals: ",
    ] {
        assert!(text.text().contains(line), "{line}: {}", text.text());
    }
    assert!(!text.text().contains("stored"), "{}", text.text());

    let no_sheet = dimo(&["detect", s(&drawing), "--sheet", "2"]);
    assert_eq!(no_sheet.code, 2);
    assert!(
        no_sheet.stderr.contains("no sheet 2"),
        "{}",
        no_sheet.stderr
    );

    // A dry run reads the project and changes nothing.
    let before = fs::read(&project).unwrap();
    let dry = dimo(&["detect", s(&project), "--sheet", "1", "--json", "--dry-run"]);
    assert_eq!(dry.code, 0, "{}", dry.stderr);
    assert_eq!(dry.json()["source"]["kind"], "project");
    assert_eq!(dry.json()["stored"], 0);
    assert_eq!(dry.json()["sheets"][0]["layout"], sheet["layout"]);
    assert_eq!(fs::read(&project).unwrap(), before);

    // A project that is open elsewhere is not touched.
    let owner = LockOwner {
        user: "tester".into(),
        pid: 1,
        since: Timestamp::parse("2026-10-09T14:03:21Z").unwrap(),
    };
    let open = ProjectSession::open(&project, &owner).unwrap();
    let locked = dimo(&["detect", s(&project)]);
    assert_eq!(locked.code, 2, "{}", locked.stderr);
    assert!(
        locked.stderr.contains("cannot open the project"),
        "{}",
        locked.stderr
    );
    drop(open);
    assert_eq!(fs::read(&project).unwrap(), before);

    // ADR 0006: the proposals become pending proposals of the project, nothing is accepted.
    let stored = dimo(&["detect", s(&project), "--json"]);
    assert_eq!(stored.code, 0, "{}", stored.stderr);
    let report = stored.json();
    let found = report["sheets"][0]["proposals"].as_array().unwrap().len();
    assert!(found > 0, "{report}");
    assert_eq!(report["stored"], found);
    let saved = dimo_io::project::ProjectFile::load(&project)
        .unwrap()
        .file
        .project;
    assert_eq!(saved.characteristics.len(), 1, "nothing is accepted");
    assert_eq!(saved.proposals.len(), found);
    assert!(saved.proposals.iter().all(|p| !p.rejected));
    assert!(saved.proposals.iter().all(
        |p| p.proposal.origin == dimo_core::Origin::AutoDetect && p.proposal.job_id == Some(1)
    ));

    // A second run proposes nothing the project already has.
    let again = dimo(&["detect", s(&project)]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert!(
        again.text().contains("stored as pending proposals: 0"),
        "{}",
        again.text()
    );
    let saved = dimo_io::project::ProjectFile::load(&project)
        .unwrap()
        .file
        .project;
    assert_eq!(saved.proposals.len(), found);

    // The corpus drawing reads too: its 23 dimensions and the note in the title block.
    let corpus = dimo(&["detect", s(&corpus_drawing()), "--json"]);
    assert_eq!(corpus.code, 0, "{}", corpus.stderr);
    assert_eq!(
        corpus.json()["sheets"][0]["proposals"]
            .as_array()
            .unwrap()
            .len(),
        24
    );
}

#[test]
#[allow(clippy::too_many_lines, reason = "one scenario, read top to bottom")]
fn batch_runs_a_folder_and_goes_on_after_a_failing_file() {
    if !pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("drawings");
    fs::create_dir(&folder).unwrap();
    fs::copy(corpus_drawing(), folder.join("b_corpus.pdf")).unwrap();
    let synthetic = synthetic_drawing(&folder);
    fs::rename(&synthetic, folder.join("a_synthetic.pdf")).unwrap();
    fs::write(
        folder.join("c_broken.pdf"),
        b"%PDF-1.7 this is not a drawing",
    )
    .unwrap();
    fs::write(folder.join("notes.txt"), b"not a drawing").unwrap();

    let mut summaries = Vec::new();
    for name in ["out1", "out2"] {
        let out = dir.path().join(name);
        let run = dimo(&[
            "batch",
            s(&folder),
            "--out",
            s(&out),
            "--export",
            "csv,json,xlsx,ballooned-pdf",
            "--report",
            "check-sheet",
            "--date",
            "2026-10-13",
            "--general",
            "ISO 2768-mK",
            "--json",
        ]);
        assert_eq!(run.code, 1, "one file fails: {}", run.stderr);
        assert!(run.stderr.contains("c_broken.pdf"), "{}", run.stderr);
        let summary = run.json();
        assert_eq!(summary["format"], "dimo.batch");
        assert_eq!(summary["ok"], 2);
        assert_eq!(summary["failed"], 1);
        let files = summary["files"].as_array().unwrap();
        let names: Vec<&str> = files.iter().map(|f| f["file"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            ["a_synthetic.pdf", "b_corpus.pdf", "c_broken.pdf"],
            "name order"
        );
        assert_eq!(files[0]["status"], "ok");
        assert_eq!(files[0]["detection"], "sheet");
        assert!(files[0]["proposals"].as_u64().unwrap() > 0);
        assert_eq!(files[0]["outputs"].as_array().unwrap().len(), 5);
        assert_eq!(files[2]["status"], "failed");
        assert!(out.join("a_synthetic.dimo").is_file());
        assert!(out.join("a_synthetic_characteristics.json").is_file());
        assert!(out.join("b_corpus_check-sheet.pdf").is_file());
        assert!(!out.join("c_broken.dimo").exists());
        summaries.push((out, summary));
    }
    // Same folder, same options: the same files and the same summary apart from the folder.
    let (first, second) = (&summaries[0], &summaries[1]);
    let mut names: Vec<String> = fs::read_dir(&first.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.len(), 12, "{names:?}");
    for name in &names {
        assert_eq!(
            fs::read(first.0.join(name)).unwrap(),
            fs::read(second.0.join(name)).unwrap(),
            "{name}"
        );
    }
    // The summaries differ only in the folder the paths name.
    let unplaced = |summary: &Value| {
        let mut files = summary["files"].clone();
        for file in files.as_array_mut().unwrap() {
            file["project"] = Value::Null;
            for output in file["outputs"].as_array_mut().unwrap() {
                output["path"] = Value::Null;
            }
            // Errors name the files they are about.
            file["errors"] = Value::Null;
        }
        files
    };
    assert_eq!(unplaced(&first.1), unplaced(&second.1));

    // The table, and a project that exists is not replaced without --force.
    let out = &first.0;
    let again = dimo(&["batch", s(&folder), "--out", s(out)]);
    assert_eq!(again.code, 1);
    let table = again.text();
    assert!(table.starts_with("File"), "{table}");
    assert!(table.contains("3 files, 0 ok, 3 failed"), "{table}");
    assert!(again.stderr.contains("--force"), "{}", again.stderr);

    // An empty folder is not a success; a missing one is a usage error.
    let empty = dir.path().join("empty");
    fs::create_dir(&empty).unwrap();
    let nothing = dimo(&["batch", s(&empty), "--out", s(&dir.path().join("out3"))]);
    assert_eq!(nothing.code, 1);
    let missing = dimo(&[
        "batch",
        s(&dir.path().join("none")),
        "--out",
        s(&dir.path().join("out4")),
    ]);
    assert_eq!(missing.code, 2);
    let report_as_export = dimo(&[
        "batch",
        s(&folder),
        "--out",
        s(out),
        "--export",
        "check-sheet-pdf",
    ]);
    assert_eq!(report_as_export.code, 2);
}
