//! First article inspection forms and the initial sample inspection report (A.23, FR-EXP-02,
//! FR-EXP-03, FR-EXP-11, D-31): data JSON snapshots, the published form data schema, title block
//! fields and locations, byte identical PDF and XLSX renders in both languages, one form 3 per
//! part, large forms, and snapshots of the workbook text.
//!
//! The extracted PDF text snapshots need PDFium and live in
//! `crates/dimo-cli/tests/report_text.rs`. `DIMO_REPORT_SAMPLES_DIR=<dir>` keeps the rendered
//! files for a visual check.

#![allow(clippy::expect_used, clippy::unwrap_used)] // Test crate; rust.md allows them in tests.

#[path = "common/fixture.rs"]
mod fixture;

use std::fmt::Write as _;
use std::io::Read;
use std::path::PathBuf;

use dimo_core::{Language, Project};
use dimo_report::{
    FormKind, FormModel, FormOptions, ReportDocument, TemplateSet, form_data_schema_json,
    render_form, render_form_xlsx,
};

const FORMS: [FormKind; 2] = [FormKind::FirstArticle, FormKind::InitialSample];
const LANGUAGES: [Language; 2] = [Language::En, Language::De];

fn bundled() -> TemplateSet {
    TemplateSet::bundled("dimo-default").expect("bundled template set")
}

fn model(project: &Project, kind: FormKind, language: Language) -> FormModel {
    FormModel::build(project, &FormOptions::new(kind, language)).expect("model")
}

fn pretty(model: &FormModel) -> String {
    let mut text = serde_json::to_string_pretty(&model.to_json().expect("json")).expect("text");
    text.push('\n');
    text
}

fn repo_root() -> PathBuf {
    PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it")).join("../..")
}

fn keep_sample(name: &str, bytes: &[u8]) {
    if let Some(dir) = std::env::var_os("DIMO_REPORT_SAMPLES_DIR") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("samples dir");
        std::fs::write(dir.join(name), bytes).expect("write sample");
    }
}

/// Number of pages of a PDF written by Typst: the `/Count` of its page tree.
fn page_count(pdf: &[u8]) -> usize {
    let text = String::from_utf8_lossy(pdf);
    text.split("/Count ")
        .skip(1)
        .filter_map(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .max()
        .unwrap_or(0)
}

fn detailed() -> Project {
    fixture::with_drawing_details(fixture::project())
}

#[test]
fn form_kinds_map_to_their_documents() {
    for kind in FORMS {
        assert_eq!(FormKind::of(kind.document()), Some(kind));
        assert!(kind.document().is_form());
    }
    assert_eq!(FormKind::of(ReportDocument::CheckSheet), None);
    assert_eq!(FormKind::of(ReportDocument::InspectionReport), None);
    let set = bundled();
    for document in ReportDocument::ALL {
        assert!(set.document(document.name()).is_ok(), "{document:?}");
    }
}

#[test]
fn first_article_data_english() {
    insta::assert_snapshot!(pretty(&model(
        &detailed(),
        FormKind::FirstArticle,
        Language::En
    )));
}

#[test]
fn initial_sample_data_german() {
    insta::assert_snapshot!(pretty(&model(
        &detailed(),
        FormKind::InitialSample,
        Language::De
    )));
}

/// The forms print the rows, samples, verdicts and signatures of the inspection report.
#[test]
fn forms_print_what_the_inspection_report_prints() {
    let project = detailed();
    let report = dimo_report::ReportModel::build(
        &project,
        &dimo_report::ReportOptions::new(dimo_core::ReportKind::InspectionReport, Language::De),
    )
    .unwrap();
    for kind in FORMS {
        let form = model(&project, kind, Language::De);
        assert_eq!(form.header, report.header);
        assert_eq!(form.summary, report.summary);
        assert_eq!(form.samples, report.samples);
        assert_eq!(form.signatures, report.signatures);
        assert_eq!(form.flags, report.flags);
        let rows: Vec<_> = form.rows.iter().map(|r| r.row.clone()).collect();
        assert_eq!(rows, report.rows);
    }
}

/// Title block fields of the current revision and the sheet and zone of each characteristic.
#[test]
fn drawing_fields_and_locations_come_from_the_current_revision() {
    let form = model(&detailed(), FormKind::FirstArticle, Language::En);
    assert_eq!(form.drawing.number, "BR-2041-D");
    assert_eq!(form.drawing.material, "S235JR");
    assert_eq!(form.drawing.general_tolerance, "ISO 2768-mK");
    assert_eq!(form.drawing.sheets, "1");
    let located: Vec<(&str, &str, &str)> = form
        .rows
        .iter()
        .filter(|r| !r.sheet.is_empty())
        .map(|r| (r.row.number.as_str(), r.sheet.as_str(), r.zone.as_str()))
        .collect();
    // The balloons sit top left, in the middle and bottom right of the 8 by 6 grid.
    assert_eq!(
        located,
        [("1", "1", "C5"), ("2", "1", "A1"), ("3", "1", "F8")]
    );

    // Without title block and grid the fields stay empty.
    let plain = model(&fixture::project(), FormKind::FirstArticle, Language::En);
    assert_eq!(plain.drawing.number, "");
    assert_eq!(plain.drawing.material, "");
    assert_eq!(plain.drawing.general_tolerance, "");
    assert!(
        plain
            .rows
            .iter()
            .all(|r| r.sheet.is_empty() && r.zone.is_empty())
    );
}

/// Without a general tolerance in the title block the form prints the one of the project
/// settings; the title block wins when it has one.
#[test]
fn general_tolerance_falls_back_to_the_project_settings() {
    let class = |id: &str, class: &str| dimo_core::TableClass {
        table: dimo_core::TableRef {
            id: id.into(),
            version: 1,
        },
        class: class.into(),
    };
    let mut project = fixture::project();
    project.settings.tolerance.general = Some(class("iso-2768-1", "m"));
    project.settings.tolerance.general_geometric = Some(class("iso-2768-2", "K"));
    let form = model(&project, FormKind::InitialSample, Language::En);
    assert_eq!(form.drawing.general_tolerance, "ISO 2768-1 m, ISO 2768-2 K");
    let mut detailed = fixture::with_drawing_details(project);
    detailed.settings.tolerance.general_geometric = None;
    let form = model(&detailed, FormKind::InitialSample, Language::En);
    assert_eq!(form.drawing.general_tolerance, "ISO 2768-mK");
}

#[test]
fn committed_schema_is_current() {
    let path = repo_root().join("docs/schema/form-data.schema.json");
    let generated = form_data_schema_json();
    if std::env::var_os("DIMO_UPDATE_SCHEMA").is_some() {
        std::fs::write(&path, &generated).expect("write schema");
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == generated,
        "docs/schema/form-data.schema.json is stale. Regenerate with ./scripts/regen.sh or \
         DIMO_UPDATE_SCHEMA=1 cargo test -p dimo-report --test forms, update \
         data/templates/README.md, and increase FORM_DATA_FORMAT_VERSION if a field was \
         removed or changed meaning"
    );
}

#[test]
fn data_matches_the_published_schema() {
    let schema: serde_json::Value = serde_json::from_str(&form_data_schema_json()).unwrap();
    let mut schemas = boon::Schemas::new();
    let mut compiler = boon::Compiler::new();
    compiler
        .add_resource("urn:dimo:form-data.schema.json", schema)
        .unwrap();
    let index = compiler
        .compile("urn:dimo:form-data.schema.json", &mut schemas)
        .unwrap();
    for project in [detailed(), fixture::without_samples()] {
        for kind in FORMS {
            for language in LANGUAGES {
                let data = model(&project, kind, language).to_json().unwrap();
                if let Err(error) = schemas.validate(&data, index) {
                    panic!("form data does not match the schema: {error:#}");
                }
            }
        }
    }
}

/// Both forms in both languages render as PDF and XLSX, twice byte identical (FR-EXP-11).
#[test]
fn forms_render_byte_identical_in_both_languages() {
    let set = bundled();
    for (project, name) in [
        (detailed(), "fixture"),
        (fixture::without_samples(), "blank"),
    ] {
        for kind in FORMS {
            for language in LANGUAGES {
                let model = model(&project, kind, language);
                let first = render_form(&set, &model).expect("render");
                typst::comemo::evict(0);
                let second = render_form(&set, &model).expect("render");
                assert!(first == second, "{kind:?} {language:?} PDF differs");
                assert!(first.starts_with(b"%PDF-"));
                let xlsx = render_form_xlsx(&set, &model).expect("xlsx");
                assert_eq!(xlsx, render_form_xlsx(&set, &model).expect("xlsx"));
                let stem = format!("{name}_{}_{}", kind.document().name(), language.code());
                keep_sample(&format!("{stem}.pdf"), &first);
                keep_sample(&format!("{stem}.xlsx"), &xlsx);
            }
        }
    }
}

/// Form 3 is printed once per part: forms 1 and 2, then one form 3 for each of 12 parts. The
/// initial sample report prints the parts in column blocks.
#[test]
fn first_article_prints_form_3_per_part() {
    let set = bundled();
    let project = fixture::with_samples(12);
    let fai = render_form(&set, &model(&project, FormKind::FirstArticle, Language::En)).unwrap();
    assert!(page_count(&fai) >= 14, "{} pages", page_count(&fai));
    let isr = model(&project, FormKind::InitialSample, Language::En);
    assert_eq!(isr.column_blocks.len(), 2);
    let pdf = render_form(&set, &isr).unwrap();
    assert!(page_count(&pdf) >= 3, "{} pages", page_count(&pdf));
    keep_sample("twelve_first-article_en.pdf", &fai);
    keep_sample("twelve_initial-sample_en.pdf", &pdf);
}

/// 300 rows by 3 parts: multi page forms.
#[test]
fn large_forms_render_on_several_pages() {
    let set = bundled();
    let project = fixture::large(300, 3);
    for kind in FORMS {
        let model = model(&project, kind, Language::De);
        assert_eq!(model.rows.len(), 300);
        let pdf = render_form(&set, &model).unwrap();
        assert!(
            page_count(&pdf) >= 10,
            "{kind:?}: {} pages",
            page_count(&pdf)
        );
        render_form_xlsx(&set, &model).unwrap();
    }
}

/// Sheet names and the text of every cell of a workbook, one sheet after the other, from the
/// shared strings and the cell values, for a readable snapshot.
fn workbook_text(bytes: &[u8]) -> String {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut read = |name: &str| {
        let mut text = String::new();
        archive
            .by_name(name)
            .unwrap_or_else(|_| panic!("entry {name}"))
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    let strings: Vec<String> = between_all(&read("xl/sharedStrings.xml"), "<si>", "</si>")
        .into_iter()
        .map(|si| {
            between_all(&si, "<t", "</t>")
                .into_iter()
                .map(|t| t.split_once('>').map_or(t.clone(), |(_, v)| v.to_owned()))
                .collect::<String>()
        })
        .collect();
    let workbook = read("xl/workbook.xml");
    let names: Vec<String> = between_all(&workbook, "<sheet ", "/>")
        .into_iter()
        .map(|s| attribute(&s, "name"))
        .collect();
    let mut out = String::new();
    for (i, name) in names.iter().enumerate() {
        let _ = writeln!(out, "=== {name}");
        let sheet = read(&format!("xl/worksheets/sheet{}.xml", i + 1));
        for row in between_all(&sheet, "<row ", "</row>") {
            let cells: Vec<String> = between_all(&row, "<c ", "</c>")
                .into_iter()
                .filter_map(|c| {
                    let reference = attribute(&c, "r");
                    let value = between_all(&c, "<v>", "</v>").into_iter().next()?;
                    let text = if c.contains("t=\"s\"") {
                        strings[value.parse::<usize>().ok()?].clone()
                    } else {
                        value
                    };
                    Some(format!("{reference}={}", text.replace('\n', "/")))
                })
                .collect();
            if !cells.is_empty() {
                let _ = writeln!(out, "{}", cells.join(" | "));
            }
        }
    }
    out
}

fn between_all(text: &str, start: &str, end: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(start) {
        let after = &rest[at + start.len()..];
        let Some(stop) = after.find(end) else { break };
        out.push(after[..stop].to_owned());
        rest = &after[stop + end.len()..];
    }
    out
}

fn attribute(element: &str, name: &str) -> String {
    let key = format!("{name}=\"");
    element
        .find(&key)
        .map(|at| {
            let rest = &element[at + key.len()..];
            rest[..rest.find('"').unwrap_or(rest.len())].to_owned()
        })
        .unwrap_or_default()
}

#[test]
fn first_article_workbook_german() {
    let set = bundled();
    let bytes = render_form_xlsx(
        &set,
        &model(&detailed(), FormKind::FirstArticle, Language::De),
    )
    .unwrap();
    insta::assert_snapshot!(workbook_text(&bytes));
}

#[test]
fn initial_sample_workbook_english() {
    let set = bundled();
    let bytes = render_form_xlsx(
        &set,
        &model(&detailed(), FormKind::InitialSample, Language::En),
    )
    .unwrap();
    insta::assert_snapshot!(workbook_text(&bytes));
}

/// Without parts the first article workbook has one empty form 3.
#[test]
fn first_article_workbook_without_parts_has_one_form_3() {
    let set = bundled();
    let bytes = render_form_xlsx(
        &set,
        &model(
            &fixture::without_samples(),
            FormKind::FirstArticle,
            Language::En,
        ),
    )
    .unwrap();
    let text = workbook_text(&bytes);
    let sheets: Vec<&str> = text.lines().filter(|l| l.starts_with("=== ")).collect();
    assert_eq!(sheets, ["=== Form 1", "=== Form 2", "=== Form 3"]);
    assert!(text.contains("No parts entered"), "{text}");
}
