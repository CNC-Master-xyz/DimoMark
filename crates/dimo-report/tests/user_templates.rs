//! User report templates, packs and the template folder (A.22, FR-EXP-07, FR-EXP-08): validation
//! of a set from outside, rendering a user set, broken templates reported with file and line,
//! packs and folders giving the same bytes (FR-EXP-11), and the sandbox for a user set
//! (NFR-SEC-05).

#![allow(clippy::expect_used, clippy::unwrap_used)] // Test crate; rust.md allows them in tests.

#[path = "common/fixture.rs"]
mod fixture;

use std::fmt::Write as _;

use dimo_core::{Language, ReportKind};
use dimo_report::library::{TemplateLibrary, load_path};
use dimo_report::pack::{PACK_EXTENSION, read_pack, write_pack};
use dimo_report::{
    FormKind, FormModel, FormOptions, ReportError, ReportModel, ReportOptions, TemplateReason,
    TemplateSet, render_form, render_report, render_xlsx,
};

fn bundled_files() -> Vec<(String, Vec<u8>)> {
    TemplateSet::bundled("dimo-default")
        .expect("bundled")
        .files()
        .iter()
        .map(|(path, bytes)| (path.clone(), bytes.clone()))
        .collect()
}

/// The bundled files under another id: a user set that renders like the default one.
fn copy_of_default(id: &str) -> TemplateSet {
    let files = bundled_files().into_iter().map(|(path, bytes)| {
        if path == "template.toml" {
            let text = String::from_utf8(bytes).expect("utf-8");
            let text = text.replace("id = \"dimo-default\"", &format!("id = \"{id}\""));
            (path, text.into_bytes())
        } else {
            (path, bytes)
        }
    });
    TemplateSet::from_user_files(files).expect("a copy of the default set is a valid user set")
}

fn manifest(body: &str) -> Vec<(String, Vec<u8>)> {
    vec![
        ("template.toml".to_owned(), body.as_bytes().to_vec()),
        ("main.typ".to_owned(), b"= Hello".to_vec()),
        (
            "labels.toml".to_owned(),
            b"[en]\na = \"x\"\n[de]\na = \"y\"\n".to_vec(),
        ),
    ]
}

/// Table driven: what a user set must satisfy, and the reason shown when it does not.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one table of cases, read top to bottom"
)]
fn user_sets_are_checked_with_a_reason() {
    type Case = (&'static str, Vec<(String, Vec<u8>)>, Option<TemplateReason>);
    let doc = "[[documents]]\nname = \"inspection-report\"\nmain = \"main.typ\"\n";
    let cases: Vec<Case> = vec![
        (
            "valid",
            manifest(&format!(
                "id = \"ok\"\nversion = 1\nlabels = \"labels.toml\"\n{doc}"
            )),
            None,
        ),
        (
            "valid without labels",
            manifest(&format!("id = \"ok-2.x_y\"\nversion = 3\n{doc}")),
            None,
        ),
        (
            "no manifest",
            vec![("main.typ".to_owned(), b"x".to_vec())],
            Some(TemplateReason::ManifestMissing),
        ),
        (
            "manifest is not TOML",
            manifest("id = "),
            Some(TemplateReason::ManifestInvalid),
        ),
        (
            "unknown manifest key",
            manifest(&format!("id = \"ok\"\nversion = 1\nextra = 1\n{doc}")),
            Some(TemplateReason::ManifestInvalid),
        ),
        (
            "version zero",
            manifest(&format!("id = \"ok\"\nversion = 0\n{doc}")),
            Some(TemplateReason::ManifestInvalid),
        ),
        (
            "empty id",
            manifest(&format!("id = \"\"\nversion = 1\n{doc}")),
            Some(TemplateReason::IdInvalid),
        ),
        (
            "id with capital letters",
            manifest(&format!("id = \"Acme\"\nversion = 1\n{doc}")),
            Some(TemplateReason::IdInvalid),
        ),
        (
            "id with a slash",
            manifest(&format!("id = \"a/b\"\nversion = 1\n{doc}")),
            Some(TemplateReason::IdInvalid),
        ),
        (
            "id with dots only at the start",
            manifest(&format!("id = \".hidden\"\nversion = 1\n{doc}")),
            Some(TemplateReason::IdInvalid),
        ),
        (
            "id too long",
            manifest(&format!("id = \"{}\"\nversion = 1\n{doc}", "a".repeat(65))),
            Some(TemplateReason::IdInvalid),
        ),
        (
            "id of a Windows device",
            manifest(&format!("id = \"nul\"\nversion = 1\n{doc}")),
            Some(TemplateReason::IdInvalid),
        ),
        (
            "id of a Windows device with an extension",
            manifest(&format!("id = \"com1.x\"\nversion = 1\n{doc}")),
            Some(TemplateReason::IdInvalid),
        ),
        (
            "bundled id",
            manifest(&format!("id = \"dimo-default\"\nversion = 1\n{doc}")),
            Some(TemplateReason::IdReserved),
        ),
        (
            "no documents",
            manifest("id = \"ok\"\nversion = 1\ndocuments = []\n"),
            Some(TemplateReason::NoDocuments),
        ),
        (
            "unknown document name",
            manifest(
                "id = \"ok\"\nversion = 1\n[[documents]]\nname = \"invoice\"\nmain = \"main.typ\"\n",
            ),
            Some(TemplateReason::DocumentUnknown),
        ),
        (
            "document twice",
            manifest(&format!("id = \"ok\"\nversion = 1\n{doc}{doc}")),
            Some(TemplateReason::DocumentDuplicate),
        ),
        (
            "document file missing",
            manifest(
                "id = \"ok\"\nversion = 1\n[[documents]]\nname = \"check-sheet\"\nmain = \"gone.typ\"\n",
            ),
            Some(TemplateReason::FileMissing),
        ),
        (
            "labels file missing",
            manifest(&format!(
                "id = \"ok\"\nversion = 1\nlabels = \"gone.toml\"\n{doc}"
            )),
            Some(TemplateReason::FileMissing),
        ),
        (
            "labels without the German table",
            {
                let mut files = manifest(&format!(
                    "id = \"ok\"\nversion = 1\nlabels = \"labels.toml\"\n{doc}"
                ));
                files[2].1 = b"[en]\na = \"x\"\n".to_vec();
                files
            },
            Some(TemplateReason::LabelsInvalid),
        ),
        (
            "reserved data file",
            {
                let mut files = manifest(&format!("id = \"ok\"\nversion = 1\n{doc}"));
                files.push(("data.json".to_owned(), b"{}".to_vec()));
                files
            },
            Some(TemplateReason::PathInvalid),
        ),
        (
            "path leaves the set",
            {
                let mut files = manifest(&format!("id = \"ok\"\nversion = 1\n{doc}"));
                files.push(("../evil.typ".to_owned(), b"x".to_vec()));
                files
            },
            Some(TemplateReason::PathInvalid),
        ),
        (
            "file too large",
            {
                let mut files = manifest(&format!("id = \"ok\"\nversion = 1\n{doc}"));
                files.push((
                    "big.bin".to_owned(),
                    vec![0; dimo_report::MAX_FILE_BYTES + 1],
                ));
                files
            },
            Some(TemplateReason::TooLarge),
        ),
        (
            "too many files",
            {
                let mut files = manifest(&format!("id = \"ok\"\nversion = 1\n{doc}"));
                for i in 0..dimo_report::MAX_FILES {
                    files.push((format!("f{i}.txt"), vec![]));
                }
                files
            },
            Some(TemplateReason::TooLarge),
        ),
    ];
    for (name, files, expected) in cases {
        let result = TemplateSet::from_user_files(files);
        assert_eq!(
            result.as_ref().err().map(|p| p.reason),
            expected,
            "{name}: {result:?}"
        );
    }
}

#[test]
fn a_user_copy_renders_the_same_report_in_every_format() {
    let project = fixture::with_samples(2);
    let user = copy_of_default("acme-copy");
    let bundled = TemplateSet::bundled("dimo-default").expect("bundled");
    for language in [Language::En, Language::De] {
        let model = ReportModel::build(
            &project,
            &ReportOptions::new(ReportKind::InspectionReport, language),
        )
        .expect("model");
        let first = render_report(&user, &model).expect("pdf");
        assert_eq!(first, render_report(&user, &model).expect("pdf again"));
        assert!(first.starts_with(b"%PDF"));
        // The workbook is built from the label file of the set: same words as the default.
        assert_eq!(
            render_xlsx(&user, &model).expect("xlsx"),
            render_xlsx(&bundled, &model).expect("bundled xlsx")
        );
        let form = FormModel::build(
            &project,
            &FormOptions::new(FormKind::FirstArticle, language),
        )
        .expect("form model");
        assert_eq!(
            render_form(&user, &form).expect("form"),
            render_form(&user, &form).expect("form again")
        );
    }
}

/// A set of the user with its own Typst file: the file decides the output (FR-EXP-07). A copy of
/// the default set cannot show this, so the content here is different on purpose.
fn heading_set(heading: &str) -> TemplateSet {
    TemplateSet::from_user_files([
        (
            "template.toml".to_owned(),
            b"id = \"heading-set\"\nversion = 1\n[[documents]]\nname = \"inspection-report\"\nmain = \"main.typ\"\n"
                .to_vec(),
        ),
        ("main.typ".to_owned(), format!("= {heading}").into_bytes()),
    ])
    .expect("a small set is valid")
}

#[test]
fn the_files_of_a_user_set_decide_the_output() {
    let project = fixture::with_samples(2);
    let model = ReportModel::build(
        &project,
        &ReportOptions::new(ReportKind::InspectionReport, Language::En),
    )
    .expect("model");
    let bundled = TemplateSet::bundled("dimo-default").expect("bundled");
    let acme = render_report(&heading_set("Acme inspection form"), &model).expect("acme");
    let other = render_report(&heading_set("Another form"), &model).expect("other");
    assert!(acme.starts_with(b"%PDF"));
    assert_ne!(acme, render_report(&bundled, &model).expect("bundled"));
    assert_ne!(acme, other);
    assert_eq!(
        acme,
        render_report(&heading_set("Acme inspection form"), &model).expect("again")
    );
}

#[test]
fn a_folder_and_a_pack_of_the_same_set_give_the_same_bytes() {
    let project = fixture::with_samples(2);
    let model = ReportModel::build(
        &project,
        &ReportOptions::new(ReportKind::InspectionReport, Language::En),
    )
    .expect("model");
    let set = copy_of_default("acme-copy");
    let direct = render_report(&set, &model).expect("direct");

    let dir = tempfile::tempdir().expect("temp dir");
    let library = TemplateLibrary::new(dir.path().join("templates"));
    library.install(&set).expect("install");
    let from_folder = library.find("acme-copy").expect("installed");
    assert_eq!(render_report(&from_folder, &model).expect("folder"), direct);

    let pack = library.export(&["acme-copy".to_owned()]).expect("export");
    let pack_path = dir.path().join(format!("copy.{PACK_EXTENSION}"));
    std::fs::write(&pack_path, &pack).expect("write pack");
    let from_pack = load_path(&pack_path).expect("pack");
    assert_eq!(render_report(&from_pack, &model).expect("pack"), direct);
    // The pack of the same set is the same file.
    assert_eq!(write_pack(&[&from_pack]).expect("pack"), pack);
}

#[test]
fn the_pack_of_a_set_lists_its_files_in_a_fixed_order() {
    let set = copy_of_default("acme-copy");
    let pack = write_pack(&[&set]).expect("pack");
    let archive = dimo_core::zip_host::entry_metadata(&pack).expect("metadata");
    let mut text = String::new();
    for entry in archive {
        writeln!(
            text,
            "{} host={} method={} time={:?}",
            entry.name,
            entry.host(),
            entry.method,
            entry.dos_time_date
        )
        .expect("write");
    }
    insta::assert_snapshot!(text);
    // Reading it back gives the set.
    let sets = read_pack(&pack).expect("read");
    assert_eq!(sets[0].set.as_ref().expect("valid"), &set);
}

/// A broken template is a reason with file and line, not a crash.
#[test]
fn a_broken_template_reports_file_and_line() {
    let mut files = bundled_files();
    for (path, bytes) in &mut files {
        if path == "template.toml" {
            *bytes = String::from_utf8(bytes.clone())
                .expect("utf-8")
                .replace("id = \"dimo-default\"", "id = \"broken\"")
                .into_bytes();
        }
        if path == "inspection-report.typ" {
            bytes.extend_from_slice(b"\n#let broken = (\n");
        }
    }
    let set = TemplateSet::from_user_files(files).expect("structure is fine");
    let model = ReportModel::build(
        &fixture::project(),
        &ReportOptions::new(ReportKind::InspectionReport, Language::En),
    )
    .expect("model");
    let error = render_report(&set, &model).expect_err("must not render");
    let ReportError::Compile(diagnostics) = &error else {
        panic!("expected a compile error, got {error:?}");
    };
    assert_eq!(
        diagnostics[0].file.as_deref(),
        Some("inspection-report.typ")
    );
    assert!(diagnostics[0].line.is_some());
    insta::assert_snapshot!(
        "broken_template_message",
        error.to_string().replace(|c: char| c.is_ascii_digit(), "#")
    );
}

#[test]
fn a_set_without_the_document_says_so() {
    let doc = "[[documents]]\nname = \"check-sheet\"\nmain = \"main.typ\"\n";
    let set = TemplateSet::from_user_files(manifest(&format!(
        "id = \"only-check\"\nversion = 1\nlabels = \"labels.toml\"\n{doc}"
    )))
    .expect("valid");
    let model = ReportModel::build(
        &fixture::project(),
        &ReportOptions::new(ReportKind::InspectionReport, Language::En),
    )
    .expect("model");
    assert!(matches!(
        render_report(&set, &model),
        Err(ReportError::UnknownDocument { .. })
    ));
    // The workbook needs labels the template does not have.
    assert!(matches!(
        render_xlsx(&set, &model),
        Err(ReportError::MissingLabel { .. })
    ));
}

/// The sandbox applies to user sets exactly as to the bundled one (NFR-SEC-05).
#[test]
fn a_user_template_cannot_read_outside_its_set() {
    let mut files = bundled_files();
    for (path, bytes) in &mut files {
        if path == "template.toml" {
            *bytes = String::from_utf8(bytes.clone())
                .expect("utf-8")
                .replace("id = \"dimo-default\"", "id = \"nosy\"")
                .into_bytes();
        }
        if path == "inspection-report.typ" {
            bytes.extend_from_slice(b"\n#let stolen = read(\"../../Cargo.toml\")\n");
        }
    }
    let set = TemplateSet::from_user_files(files).expect("structure is fine");
    let model = ReportModel::build(
        &fixture::project(),
        &ReportOptions::new(ReportKind::InspectionReport, Language::En),
    )
    .expect("model");
    assert!(matches!(
        render_report(&set, &model),
        Err(ReportError::Compile(_))
    ));
}
