//! The characteristic list as JSON (FR-AUT-02, FR-EXP-11): snapshot, schema, determinism and
//! the same bytes through the export registry.

#![allow(clippy::expect_used, clippy::unwrap_used)] // Test crate; rust.md allows it in tests.

#[path = "../../dimo-report/tests/common/fixture.rs"]
mod fixture;

use std::path::PathBuf;

use dimo_core::{
    Balloon, BalloonId, BalloonStyleOverride, Environment, FixedEnvironment, FrameSegment,
    GeometricFrame, GeometricSymbol, Language, OrientedBox, Point, Project, Rect, SourceRegion,
    TextSource, Timestamp, ZoneGrid, ZoneShape,
};
use dimo_export::{
    BalloonMode, CharacteristicList, ExportFormat, RenderOptions, Source,
    characteristics_schema_json, render,
};

/// The report fixture with two balloons, a zone grid, source regions and a feature control
/// frame, so every location key has a value.
fn project() -> Project {
    let mut project = fixture::project();
    let sheet = project.revisions[0].sheets[0].id;
    project.revisions[0].sheets[0].zone_grid = Some(ZoneGrid {
        frame: Rect::new(50.0, 50.0, 1000.0, 600.0),
        column_labels: ["1", "2", "3", "4"].map(String::from).to_vec(),
        row_labels: ["A", "B", "C"].map(String::from).to_vec(),
    });
    let mut env = FixedEnvironment::new();
    for _ in 0..200 {
        env.new_uuid();
    }
    let at = |x, y| Point { x, y };
    // The bore (number 1) has a balloon in zone B3 and a second one outside the frame.
    let bore = project.characteristics[1].id;
    for (position, anchor) in [
        (at(700.0, 300.0), at(690.0, 320.0)),
        (at(20.0, 20.0), at(30.0, 30.0)),
    ] {
        project.balloons.push(Balloon {
            id: BalloonId::from_uuid(env.new_uuid()),
            characteristic: bore,
            sheet,
            position,
            anchor,
            style: BalloonStyleOverride::default(),
        });
    }
    project.characteristics[1].sources = vec![SourceRegion {
        sheet,
        region: OrientedBox {
            center: at(100.0, 100.0),
            size: dimo_core::Size {
                width: 40.0,
                height: 10.0,
            },
            angle: 0.0,
        },
        text_source: TextSource::PdfText,
        raw_text: Some("\u{2300}30 H7".into()),
    }];
    // Number 2 has a source region only, in zone A1.
    project.characteristics[0].sources = vec![SourceRegion {
        sheet,
        region: OrientedBox {
            center: at(80.0, 70.0),
            size: dimo_core::Size {
                width: 30.0,
                height: 8.0,
            },
            angle: 90.0,
        },
        text_source: TextSource::Manual,
        raw_text: None,
    }];
    // Number 5 gets a feature control frame.
    let c5 = &mut project.characteristics[4];
    c5.kind = dimo_core::characteristic::CharacteristicKind::Geometric;
    c5.geometric = Some(GeometricFrame::single(FrameSegment {
        symbol: GeometricSymbol::Flatness,
        zone_shape: ZoneShape::Width,
        tolerance: dimo_core::decimal::parse_decimal("0.05"),
        modifiers: Vec::new(),
        extra: Vec::new(),
        primary: None,
        secondary: None,
        tertiary: None,
    }));
    project
}

fn modified() -> Timestamp {
    Timestamp::parse("2026-10-13T08:00:00Z").unwrap()
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn the_list_snapshot() {
    insta::assert_snapshot!(CharacteristicList::of(&project()).to_json());
}

#[test]
fn rejected_characteristics_are_left_out_and_numbers_sort() {
    let list = CharacteristicList::of(&project());
    let numbers: Vec<String> = list
        .characteristics
        .iter()
        .map(|c| c.number.to_string())
        .collect();
    assert_eq!(numbers, ["1", "2", "3", "4", "5", "6", "7", "8", "10"]);
    assert_eq!(list.format, "dimo.characteristics");
    assert_eq!(list.format_version, 1);
}

#[test]
fn zones_come_from_the_balloon_first_then_the_source() {
    let list = CharacteristicList::of(&project());
    let bore = &list.characteristics[0];
    assert_eq!(bore.zone.as_ref().map(|z| z.label.as_str()), Some("B3"));
    assert_eq!(bore.balloons.len(), 2);
    assert!(bore.balloons[1].zone.is_none(), "outside the frame");
    let second = &list.characteristics[1];
    assert_eq!(second.zone.as_ref().map(|z| z.label.as_str()), Some("A1"));
    assert!(list.characteristics[2].zone.is_none());
}

#[test]
fn decimals_stay_exact_strings() {
    let text = CharacteristicList::of(&project()).to_json();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let bore = &json["characteristics"][0];
    assert_eq!(bore["upper_limit"], "30.021");
    assert_eq!(bore["lower_limit"], "30.000", "the scale is kept");
    assert_eq!(bore["nominal"], "30");
    assert_eq!(json["characteristics"][2]["nominal"], "45");
    assert!(json["characteristics"][3]["upper_limit"].is_null());
}

#[test]
fn the_registry_renders_the_same_bytes_twice() {
    let project = project();
    let modified = modified();
    let source = Source {
        project: &project,
        modified: &modified,
        drawing: None,
    };
    let options = RenderOptions {
        format: ExportFormat::CharacteristicsJson,
        language: Language::En,
        balloons: BalloonMode::PageContent,
        blank_columns: 4,
    };
    let first = render(&source, options, None).unwrap();
    assert_eq!(first, render(&source, options, None).unwrap());
    assert_eq!(
        first,
        CharacteristicList::of(&project).to_json().into_bytes()
    );
    assert!(first.ends_with(b"}\n"));
}

#[test]
fn committed_schema_is_current() {
    let path = repo_root().join("docs/schema/characteristics.schema.json");
    let generated = characteristics_schema_json();
    if std::env::var_os("DIMO_UPDATE_SCHEMA").is_some() {
        std::fs::write(&path, &generated).expect("write schema");
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == generated,
        "docs/schema/characteristics.schema.json is stale. Regenerate with ./scripts/regen.sh or \
         DIMO_UPDATE_SCHEMA=1 cargo test -p dimo-export --test characteristics_json \
         committed_schema_is_current, and consider raising format_version if a key was removed"
    );
}

#[test]
fn the_list_matches_the_published_schema() {
    let schema: serde_json::Value = serde_json::from_str(&characteristics_schema_json()).unwrap();
    let mut schemas = boon::Schemas::new();
    let mut compiler = boon::Compiler::new();
    compiler
        .add_resource("urn:dimo:characteristics.schema.json", schema)
        .unwrap();
    let index = compiler
        .compile("urn:dimo:characteristics.schema.json", &mut schemas)
        .unwrap();
    let data: serde_json::Value =
        serde_json::from_str(&CharacteristicList::of(&project()).to_json()).unwrap();
    if let Err(error) = schemas.validate(&data, index) {
        panic!("the list does not match the schema: {error:#}");
    }
}
