//! General geometric tolerances and the general tolerances of welded constructions and thermal
//! cutting (A.6, FR-TOL-03, FR-TOL-05): lookups, the engine level, the designations, the
//! explanations and the format rules they added.
//!
//! The tables are drafts (D-43) and are read from the folder, so the tests also run in a
//! release build, which leaves drafts out. The consistency checks catch typing errors; they do
//! not replace the owner's check against the printed source.

#![allow(clippy::unwrap_used)] // Test crate; rust.md allows unwrap in tests.

mod common;

use std::fmt::Write as _;

use common::d;
use dimo_core::Language;
use dimo_core::characteristic::{Length, Unit};
use dimo_core::derivation::{DerivationHint, DerivationRule, TableRef};
use dimo_core::project::{TableClass, ToleranceSettings};
use dimo_notation::parse_callout;
use dimo_tolerance::general::{ISO_2768_1, ISO_2768_2, ISO_9013, ISO_13920};
use dimo_tolerance::{
    AppliesTo, ExplainValues, GeneralDesignation, GeometricCharacteristic, Interpretation,
    LookupError, Measures, Note, RangeOf, Table, TableError, ToleranceContext, explain,
    explain_geometric, general_geometric, interpret_with,
};
use rust_decimal::Decimal;

fn table(id: &str) -> Table {
    common::all_tables().get(id).unwrap().clone()
}

fn context(id: &str, class: &str) -> ToleranceContext {
    let settings = ToleranceSettings {
        general: Some(TableClass {
            table: TableRef {
                id: id.into(),
                version: 1,
            },
            class: class.into(),
        }),
        ..ToleranceSettings::default()
    };
    ToleranceContext::for_project(&settings, common::all_tables(), []).unwrap()
}

fn mm(value: &str) -> Length {
    Length {
        value: d(value),
        unit: Unit::Mm,
    }
}

fn run(text: &str, ctx: &ToleranceContext, measures: Measures) -> Interpretation {
    interpret_with(&parse_callout(text).unwrap(), ctx, &measures)
}

fn both(title: &str, i: &Interpretation) -> String {
    let values = ExplainValues::from(i);
    format!(
        "{title}\nen: {}\nde: {}\n",
        explain(&i.derivation, &values, Language::En),
        explain(&i.derivation, &values, Language::De)
    )
}

// ---------------------------------------------------------------------------------------------
// Geometric tolerances (FR-TOL-03)

#[test]
fn iso_2768_2_lookups() {
    let t = table(ISO_2768_2);
    assert!(t.is_draft());
    assert_eq!(t.geometric_classes(), ["H", "K", "L"]);
    // No class for linear dimensions: the table is not offered as a general tolerance.
    assert_eq!(t.classes(), Vec::<String>::new());

    let found = t
        .geometric(
            GeometricCharacteristic::Perpendicularity,
            "K",
            Some(d("80")),
        )
        .unwrap();
    assert_eq!(found.value, d("0.4"));
    assert_eq!(found.part, "perpendicularity");
    assert_eq!(found.range_of, RangeOf::ShorterSide);
    assert_eq!(found.range.to_string(), "up to and including 100");
    assert!(found.draft);

    // Straightness and flatness share one part.
    for characteristic in [
        GeometricCharacteristic::Straightness,
        GeometricCharacteristic::Flatness,
    ] {
        let found = t.geometric(characteristic, "H", Some(d("250"))).unwrap();
        assert_eq!(found.value, d("0.2"));
        assert_eq!(found.part, "straightness_flatness");
        assert_eq!(found.characteristic, characteristic);
    }

    // Circular run-out holds for any size and needs no length.
    let run_out = GeometricCharacteristic::CircularRunOut;
    assert_eq!(t.geometric(run_out, "L", None).unwrap().value, d("0.5"));
    assert_eq!(
        t.geometric(run_out, "L", Some(d("12345"))).unwrap().value,
        d("0.5")
    );
    assert!(
        t.geometric(run_out, "L", None)
            .unwrap()
            .range
            .is_unbounded()
    );

    let perpendicularity = GeometricCharacteristic::Perpendicularity;
    assert!(matches!(
        t.geometric(perpendicularity, "K", None),
        Err(LookupError::LengthRequired { .. })
    ));
    assert!(matches!(
        t.geometric(perpendicularity, "K", Some(d("3001"))),
        Err(LookupError::OutOfRange { .. })
    ));
    assert!(matches!(
        t.geometric(perpendicularity, "m", Some(d("10"))),
        Err(LookupError::UnknownColumn { .. })
    ));
    assert!(matches!(
        t.geometric(perpendicularity, "K", Some(d("0"))),
        Err(LookupError::SizeNotPositive { .. })
    ));
    assert!(matches!(
        t.geometric(GeometricCharacteristic::Parallelism, "K", Some(d("10"))),
        Err(LookupError::NoGeometricPart { .. })
    ));
    // The table has no part for linear dimensions.
    assert!(matches!(
        t.general(AppliesTo::Linear, "K", d("10")),
        Err(LookupError::NoPart { .. })
    ));
}

#[test]
fn general_geometric_answers_from_a_designation() {
    let tables = common::all_tables();
    let designation = GeneralDesignation::parse("ISO 2768-mK").unwrap();
    let geometric = designation.geometric.unwrap();
    let found = general_geometric(
        &tables,
        geometric.table,
        &geometric.class,
        GeometricCharacteristic::Symmetry,
        Some(d("250")),
    )
    .unwrap();
    assert_eq!(found.value, d("0.6"));

    let designation = GeneralDesignation::parse("ISO 13920-BF").unwrap();
    let geometric = designation.geometric.unwrap();
    let found = general_geometric(
        &tables,
        geometric.table,
        &geometric.class,
        GeometricCharacteristic::Flatness,
        Some(d("1500")),
    )
    .unwrap();
    assert_eq!(found.value, d("4.5"));
    assert_eq!(found.range_of, RangeOf::LongerSide);

    assert!(matches!(
        general_geometric(
            &tables,
            "missing",
            "K",
            GeometricCharacteristic::Flatness,
            None
        ),
        Err(LookupError::NoGeometricPart { .. })
    ));
}

/// Every class a designation can name is a column of the table it points to.
#[test]
fn designation_classes_exist_in_the_tables() {
    let tables = common::all_tables();
    let mut seen = 0;
    let texts = ["f", "m", "c", "v"]
        .iter()
        .flat_map(|l| {
            ["H", "K", "L"]
                .iter()
                .map(move |g| format!("ISO 2768-{l}{g}"))
        })
        .chain(["A", "B", "C", "D"].iter().flat_map(|l| {
            ["E", "F", "G", "H"]
                .iter()
                .map(move |g| format!("ISO 13920-{l}{g}"))
        }))
        .chain(["ISO 9013-1".to_owned(), "ISO 9013-2".to_owned()]);
    for text in texts {
        let designation = GeneralDesignation::parse(&text).unwrap();
        if let Some(choice) = &designation.dimensional {
            let classes = tables.get(choice.table).unwrap().classes();
            assert!(classes.contains(&choice.class), "{text}");
            seen += 1;
        }
        if let Some(choice) = &designation.geometric {
            let classes = tables.get(choice.table).unwrap().geometric_classes();
            assert!(classes.contains(&choice.class), "{text}");
            seen += 1;
        }
    }
    assert_eq!(seen, 12 * 2 + 16 * 2 + 2);
    for id in [ISO_2768_1, ISO_2768_2, ISO_13920, ISO_9013] {
        assert!(tables.get(id).is_some(), "{id}");
    }
}

// ---------------------------------------------------------------------------------------------
// Consistency of the drafted values

/// Sizes that hit every row of the new tables: every bound, next to it and far outside.
fn sizes() -> Vec<Decimal> {
    let bounds = [
        "1", "2", "3", "3.15", "6.3", "10", "30", "35", "50", "100", "120", "125", "150", "200",
        "250", "300", "315", "400", "1000", "2000", "3000", "4000", "8000", "12000", "16000",
        "20000", "50000",
    ];
    let mut out = vec![d("0.5")];
    for b in bounds {
        out.push(d(b) - d("0.01"));
        out.push(d(b));
        out.push(d(b) + d("0.01"));
    }
    out
}

/// A looser class never has a smaller value than a tighter one, and where a tighter class has
/// a value the looser one has it too.
#[test]
fn looser_classes_are_never_tighter() {
    let iso_2768_2 = table(ISO_2768_2);
    let iso_13920 = table(ISO_13920);
    let iso_9013 = table(ISO_9013);
    let mut compared = 0;
    let mut check = |values: Vec<Option<Decimal>>, what: String| {
        for pair in values.windows(2) {
            if let [Some(tight), Some(loose)] = pair {
                assert!(tight <= loose, "{what}: {tight} > {loose}");
                compared += 1;
            }
        }
    };
    for size in sizes() {
        for characteristic in GeometricCharacteristic::ALL {
            let at = |t: &Table, classes: &[&str]| -> Vec<Option<Decimal>> {
                classes
                    .iter()
                    .map(|c| {
                        t.geometric(characteristic, c, Some(size))
                            .ok()
                            .map(|g| g.value)
                    })
                    .collect()
            };
            check(
                at(&iso_2768_2, &["H", "K", "L"]),
                format!("iso-2768-2 {characteristic} at {size}"),
            );
            check(
                at(&iso_13920, &["E", "F", "G", "H"]),
                format!("iso-13920 {characteristic} at {size}"),
            );
        }
        for applies_to in [AppliesTo::Linear, AppliesTo::Angular] {
            let values = ["A", "B", "C", "D"]
                .iter()
                .map(|c| iso_13920.general(applies_to, c, size).ok().map(|g| g.value))
                .collect();
            check(values, format!("iso-13920 {applies_to:?} at {size}"));
        }
        for thickness in sizes() {
            let values = ["1", "2"]
                .iter()
                .map(|c| {
                    iso_9013
                        .general_at(AppliesTo::Linear, c, size, Some(thickness))
                        .ok()
                        .map(|g| g.value)
                })
                .collect();
            check(values, format!("iso-9013 at {size}, thickness {thickness}"));
        }
    }
    assert!(compared > 1000, "{compared}");
}

/// Length tolerances and zone widths never shrink with the size, angular tolerances never grow
/// with the leg, and thermal cutting tolerances never shrink with the thickness.
#[test]
fn values_follow_the_size() {
    let iso_2768_2 = table(ISO_2768_2);
    let iso_13920 = table(ISO_13920);
    let iso_9013 = table(ISO_9013);
    let sizes = sizes();
    let mut compared = 0;
    let mut check = |values: Vec<Option<Decimal>>, growing: bool, what: String| {
        let values: Vec<Decimal> = values.into_iter().flatten().collect();
        for pair in values.windows(2) {
            let ok = if growing {
                pair[0] <= pair[1]
            } else {
                pair[0] >= pair[1]
            };
            assert!(ok, "{what}: {} then {}", pair[0], pair[1]);
            compared += 1;
        }
    };
    for characteristic in GeometricCharacteristic::ALL {
        for (t, classes) in [
            (&iso_2768_2, ["H", "K", "L"].as_slice()),
            (&iso_13920, ["E", "F", "G", "H"].as_slice()),
        ] {
            for class in classes {
                let values = sizes
                    .iter()
                    .map(|s| {
                        t.geometric(characteristic, class, Some(*s))
                            .ok()
                            .map(|g| g.value)
                    })
                    .collect();
                check(values, true, format!("{} {characteristic} {class}", t.id()));
            }
        }
    }
    for class in ["A", "B", "C", "D"] {
        for (applies_to, growing) in [(AppliesTo::Linear, true), (AppliesTo::Angular, false)] {
            let values = sizes
                .iter()
                .map(|s| {
                    iso_13920
                        .general(applies_to, class, *s)
                        .ok()
                        .map(|g| g.value)
                })
                .collect();
            check(values, growing, format!("iso-13920 {applies_to:?} {class}"));
        }
    }
    for class in ["1", "2"] {
        let at = |size: Decimal, thickness: Decimal| {
            iso_9013
                .general_at(AppliesTo::Linear, class, size, Some(thickness))
                .ok()
                .map(|g| g.value)
        };
        for fixed in &sizes {
            let by_size = sizes.iter().map(|s| at(*s, *fixed)).collect();
            check(
                by_size,
                true,
                format!("iso-9013 {class}, thickness {fixed}"),
            );
            let by_thickness = sizes.iter().map(|t| at(*fixed, *t)).collect();
            check(
                by_thickness,
                true,
                format!("iso-9013 {class}, size {fixed}"),
            );
        }
    }
    assert!(compared > 1000, "{compared}");
}

// ---------------------------------------------------------------------------------------------
// Welded constructions and thermal cutting as general tolerance (FR-TOL-05, FR-TOL-01 level 4)

#[test]
fn iso_13920_as_general_tolerance() {
    let ctx = context(ISO_13920, "B");
    let i = run("1500", &ctx, Measures::default());
    assert_eq!((i.upper_dev, i.lower_dev), (Some(d("4")), Some(d("-4"))));
    assert_eq!(
        (i.upper_limit, i.lower_limit),
        (Some(d("1504")), Some(d("1496")))
    );
    assert!(i.derivation.draft);
    let DerivationRule::General { lookup } = &i.derivation.rule else {
        panic!("{:?}", i.derivation.rule);
    };
    assert_eq!(
        (
            lookup.table.id.as_str(),
            lookup.part.as_str(),
            lookup.class.as_str()
        ),
        ("iso-13920", "linear", "B")
    );

    // Angles go by the shorter leg, like ISO 2768-1.
    let angle = run("45°", &ctx, Measures::with_shorter_leg(Some(mm("600"))));
    assert_eq!(angle.upper_dev, Some(d("0.5")));
    assert_eq!(angle.shorter_leg, Some(mm("600")));
    let unknown = run("45°", &ctx, Measures::default());
    assert_eq!(unknown.notes, [Note::ShorterLegUnknown]);
    assert_eq!(unknown.upper_limit, None);

    // Explicit tolerances still win, and sizes below the table get a hint.
    let explicit = run("1500±1", &ctx, Measures::default());
    assert_eq!(explicit.derivation.rule, DerivationRule::Explicit);
    let small = run("1.5", &ctx, Measures::default());
    assert_eq!(small.derivation.rule, DerivationRule::NoToleranceDefined);
    assert!(matches!(
        small.derivation.hints.as_slice(),
        [DerivationHint::SizeOutsideTable { table }] if table.id == "iso-13920"
    ));
    // The table has no values for broken edges.
    let radius = run("R5", &ctx, Measures::default());
    assert_eq!(radius.derivation.rule, DerivationRule::NoToleranceDefined);
    assert_eq!(radius.derivation.hints, Vec::<DerivationHint>::new());
}

#[test]
fn iso_9013_needs_the_thickness() {
    let t = table(ISO_9013);
    assert!(t.needs_thickness(AppliesTo::Linear));
    assert!(!t.needs_thickness(AppliesTo::Angular));
    assert_eq!(t.classes(), ["1", "2"]);
    assert!(matches!(
        t.general(AppliesTo::Linear, "1", d("100")),
        Err(LookupError::ThicknessRequired { .. })
    ));
    assert!(matches!(
        t.general_at(AppliesTo::Linear, "1", d("100"), Some(d("301"))),
        Err(LookupError::ThicknessOutOfRange { .. })
    ));
    assert!(matches!(
        t.general_at(AppliesTo::Linear, "1", d("100"), Some(d("0"))),
        Err(LookupError::ThicknessOutOfRange { .. })
    ));
    assert!(matches!(
        t.general_at(AppliesTo::Linear, "1", d("5"), Some(d("60"))),
        Err(LookupError::NotDefined { .. })
    ));
    let found = t
        .general_at(AppliesTo::Linear, "2", d("500"), Some(d("12")))
        .unwrap();
    assert_eq!(found.value, d("2.3"));
    assert_eq!(found.part, "thickness_over_10_up_to_50");
    assert_eq!(
        found.thickness.unwrap().to_string(),
        "over 10 up to and including 50"
    );
    assert_eq!(found.range.to_string(), "from 315 below 1000");
    // A table that does not go by thickness ignores it.
    let iso_13920 = table(ISO_13920);
    assert_eq!(
        iso_13920
            .general_at(AppliesTo::Linear, "A", d("500"), Some(d("12")))
            .unwrap()
            .thickness,
        None
    );
}

#[test]
fn iso_9013_as_general_tolerance() {
    let ctx = context(ISO_9013, "1");
    let thick = |t: &str| Measures::default().with_thickness(Some(mm(t)));

    let i = run("500", &ctx, thick("12"));
    assert_eq!((i.upper_dev, i.lower_dev), (Some(d("1")), Some(d("-1"))));
    assert!(i.derivation.draft);
    assert_eq!(i.notes, Vec::<Note>::new());
    let DerivationRule::General { lookup } = &i.derivation.rule else {
        panic!("{:?}", i.derivation.rule);
    };
    assert_eq!(lookup.part, "thickness_over_10_up_to_50");
    assert_eq!(lookup.class, "1");

    // An inch thickness is converted exactly: 0.5 in is 12.7 mm.
    let inch = Measures::default().with_thickness(Some(Length {
        value: d("0.5"),
        unit: Unit::In,
    }));
    assert_eq!(run("500", &ctx, inch).upper_dev, Some(d("1")));

    // Without the thickness, or with one that is no length, there are no limits and a note.
    for measures in [Measures::default(), thick("0"), thick("-3")] {
        let i = run("500", &ctx, measures);
        assert_eq!(i.derivation.rule, DerivationRule::NoToleranceDefined);
        assert_eq!(i.notes, [Note::ThicknessUnknown]);
        assert_eq!((i.upper_limit, i.lower_limit), (None, None));
        assert!(!i.derivation.draft);
    }

    // A thickness or a size outside the table is a hint, like every size outside a table.
    for (text, thickness) in [("500", "301"), ("5", "60"), ("4000", "12")] {
        let i = run(text, &ctx, thick(thickness));
        assert_eq!(i.derivation.rule, DerivationRule::NoToleranceDefined);
        assert!(matches!(
            i.derivation.hints.as_slice(),
            [DerivationHint::SizeOutsideTable { table }] if table.id == "iso-9013"
        ));
        assert_eq!(i.notes, Vec::<Note>::new());
    }

    // Explicit tolerances need no thickness. Angles are not in the table.
    let explicit = run("500±0.5", &ctx, Measures::default());
    assert_eq!(explicit.derivation.rule, DerivationRule::Explicit);
    assert_eq!(explicit.notes, Vec::<Note>::new());
    let angle = run("45°", &ctx, Measures::default());
    assert_eq!(angle.derivation.rule, DerivationRule::NoToleranceDefined);
    assert_eq!(angle.notes, Vec::<Note>::new());
}

// ---------------------------------------------------------------------------------------------
// Explanations (FR-TOL-08)

#[test]
fn explain_iso_13920_linear() {
    let i = run("1500", &context(ISO_13920, "B"), Measures::default());
    insta::assert_snapshot!(both("callout: 1500, ISO 13920-B", &i));
}

#[test]
fn explain_iso_13920_angle() {
    let measures = Measures::with_shorter_leg(Some(mm("600")));
    let i = run("45°", &context(ISO_13920, "C"), measures);
    insta::assert_snapshot!(both("callout: 45°, leg 600 mm, ISO 13920-C", &i));
}

#[test]
fn explain_iso_9013() {
    let measures = Measures::default().with_thickness(Some(mm("12")));
    let i = run("500", &context(ISO_9013, "2"), measures);
    insta::assert_snapshot!(both("callout: 500, thickness 12 mm, ISO 9013-2", &i));
}

#[test]
fn explain_iso_9013_without_thickness() {
    let i = run("500", &context(ISO_9013, "2"), Measures::default());
    insta::assert_snapshot!(both("callout: 500, thickness unknown, ISO 9013-2", &i));
}

#[test]
fn explain_geometric_tolerances() {
    let tables = common::all_tables();
    let cases = [
        (
            ISO_2768_2,
            "K",
            GeometricCharacteristic::Perpendicularity,
            Some("80"),
        ),
        (
            ISO_2768_2,
            "H",
            GeometricCharacteristic::Straightness,
            Some("250"),
        ),
        (
            ISO_2768_2,
            "L",
            GeometricCharacteristic::Flatness,
            Some("0.5"),
        ),
        (
            ISO_2768_2,
            "K",
            GeometricCharacteristic::Symmetry,
            Some("1200.5"),
        ),
        (
            ISO_2768_2,
            "K",
            GeometricCharacteristic::CircularRunOut,
            None,
        ),
        (
            ISO_13920,
            "F",
            GeometricCharacteristic::Flatness,
            Some("1500"),
        ),
        (
            ISO_13920,
            "E",
            GeometricCharacteristic::Parallelism,
            Some("25000"),
        ),
    ];
    let mut out = String::new();
    for (table, class, characteristic, length) in cases {
        let length = length.map(d);
        let found = general_geometric(&tables, table, class, characteristic, length).unwrap();
        let _ = write!(
            out,
            "{table} {class} {characteristic} {length:?}\nen: {}\nde: {}\n\n",
            explain_geometric(&found, length, Language::En),
            explain_geometric(&found, length, Language::De)
        );
    }
    insta::assert_snapshot!(out);
}

// ---------------------------------------------------------------------------------------------
// Format rules of geometric parts and parts by thickness

const HEADER: &str = r#"
[table]
id = "company-a"
title = "Company table"
kind = "custom"
unit = "mm"
version = 1
status = "draft"
source = "test fixture"
"#;

const GEOMETRIC: &str = r#"
[[part]]
id = "flatness"
source = "fixture"
kind = "geometric"
characteristics = ["flatness"]
range_of = "longer_side"
value_unit = "mm"
columns = ["x"]
rows = [{ values = ["0.1"] }]
"#;

const BY_THICKNESS: &str = r#"
[[part]]
id = "thin"
source = "fixture"
kind = "symmetric"
applies_to = "linear"
thickness = { max_inclusive = "5" }
value_unit = "mm"
columns = ["x"]
rows = [{ values = ["0.1"] }]

[[part]]
id = "thick"
source = "fixture"
kind = "symmetric"
applies_to = "linear"
thickness = { min_exclusive = "5", max_inclusive = "20" }
value_unit = "mm"
columns = ["x"]
rows = [{ values = ["0.3"] }]
"#;

fn message(body: &str) -> String {
    match Table::parse("test.toml", &format!("{HEADER}{body}")) {
        Err(TableError::Invalid {
            location, message, ..
        }) => format!("{location}: {message}"),
        Err(TableError::Parse { message, .. }) => format!("parse: {message}"),
        Ok(_) => "valid".to_owned(),
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn custom_tables_may_hold_geometric_parts_and_parts_by_thickness() {
    // FR-TOL-07: user tables use the same format.
    let text = format!("{HEADER}{GEOMETRIC}{BY_THICKNESS}");
    let t = Table::parse("test.toml", &text).unwrap();
    assert_eq!(
        t.geometric(GeometricCharacteristic::Flatness, "x", None)
            .unwrap()
            .value,
        d("0.1")
    );
    let at = |thickness: &str| {
        t.general_at(AppliesTo::Linear, "x", d("10"), Some(d(thickness)))
            .map(|g| g.value)
    };
    assert_eq!(at("5").unwrap(), d("0.1"));
    assert_eq!(at("5.01").unwrap(), d("0.3"));
    assert_eq!(at("20").unwrap(), d("0.3"));
    assert!(matches!(
        at("20.01"),
        Err(LookupError::ThicknessOutOfRange { .. })
    ));
    assert_eq!(t.classes(), ["x"]);
    assert_eq!(t.geometric_classes(), ["x"]);
}

#[test]
fn validation_rules_of_geometric_parts() {
    let cases: Vec<(String, &str)> = vec![
        (
            GEOMETRIC.replace("characteristics = [\"flatness\"]\n", ""),
            "characteristics is required",
        ),
        (
            GEOMETRIC.replace(r#"["flatness"]"#, "[]"),
            "characteristics is required",
        ),
        (
            GEOMETRIC.replace(r#"["flatness"]"#, r#"["roundness"]"#),
            "unknown variant",
        ),
        (
            GEOMETRIC.replace(r#"["flatness"]"#, r#"["flatness", "flatness"]"#),
            "flatness is used twice",
        ),
        (
            format!("{GEOMETRIC}{}", GEOMETRIC.replace(r#"id = "flatness""#, r#"id = "other""#)),
            "flatness is used twice",
        ),
        (
            GEOMETRIC.replace(r#"kind = "geometric""#, "kind = \"geometric\"\napplies_to = \"linear\""),
            "applies_to is required for symmetric parts",
        ),
        (
            GEOMETRIC.replace(r#"range_of = "longer_side""#, r#"range_of = "shorter_leg""#),
            "shorter_leg is only for angular",
        ),
        (
            GEOMETRIC.replace(r#"value_unit = "mm""#, r#"value_unit = "arcmin""#),
            "arcmin",
        ),
        (
            GEOMETRIC.replace(r#""0.1""#, r#""-0.1""#),
            "negative value",
        ),
        (
            GEOMETRIC.replace(
                r#"range_of = "longer_side""#,
                "thickness = { max_inclusive = \"5\" }",
            ),
            "thickness is only for symmetric parts",
        ),
        (
            BY_THICKNESS.replace(
                "applies_to = \"linear\"\nthickness = { max_inclusive = \"5\" }",
                "applies_to = \"linear\"\nrange_of = \"shorter_side\"\nthickness = { max_inclusive = \"5\" }",
            ),
            "only for geometric parts",
        ),
    ];
    expect_messages(cases);
    // Fit tables hold neither kind.
    let fit = format!("{HEADER}{GEOMETRIC}").replace(r#"kind = "custom""#, r#"kind = "fit""#);
    let error = Table::parse("test.toml", &fit).unwrap_err().to_string();
    assert!(error.contains("no geometric parts"), "{error}");
}

#[test]
fn validation_rules_of_parts_by_thickness() {
    let cases: Vec<(String, &str)> = vec![
        // Parts by thickness follow each other like rows.
        (
            BY_THICKNESS.replace(r#"min_exclusive = "5""#, r#"min_exclusive = "6""#),
            "must start where the previous one ends",
        ),
        (
            BY_THICKNESS.replace(r#"min_exclusive = "5""#, r#"min_inclusive = "5""#),
            "must start where the previous one ends",
        ),
        (
            BY_THICKNESS.replace(r#"{ max_inclusive = "5" }"#, "{}"),
            "only the last part may omit the upper bound",
        ),
        (
            BY_THICKNESS.replace(r#"min_exclusive = "5", "#, ""),
            "only the first part may omit the lower bound",
        ),
        (
            BY_THICKNESS.replace(r#"max_inclusive = "20""#, r#"max_inclusive = "4""#),
            "lower bound is not below the upper bound",
        ),
        (
            BY_THICKNESS.replace(
                r#"{ max_inclusive = "5" }"#,
                r#"{ min_inclusive = "-1", max_inclusive = "5" }"#,
            ),
            "negative lower bound",
        ),
        (
            BY_THICKNESS.replace(
                r#"{ max_inclusive = "5" }"#,
                r#"{ max_inclusive = "5", max_exclusive = "5" }"#,
            ),
            "max_inclusive and max_exclusive together",
        ),
        // One part without thickness and one with it do not go together.
        (
            BY_THICKNESS.replace("thickness = { max_inclusive = \"5\" }\n", ""),
            "previous part for this dimension type has no thickness",
        ),
        (
            BY_THICKNESS.replace(
                "thickness = { min_exclusive = \"5\", max_inclusive = \"20\" }\n",
                "",
            ),
            "another part has the same kind",
        ),
        (
            BY_THICKNESS.replace(r#"max_inclusive = "5" }"#, r"max_inclusive = 5 }"),
            "parse",
        ),
        (
            BY_THICKNESS.replace(r#"{ max_inclusive = "5" }"#, r#"{ up_to = "5" }"#),
            "unknown field",
        ),
    ];
    expect_messages(cases);
}

fn expect_messages(cases: Vec<(String, &str)>) {
    for (body, expected) in cases {
        let message = message(&body);
        assert!(
            message.contains(expected),
            "expected {expected:?} in {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Stored derivation of a general geometric tolerance (FR-TOL-08)

/// What a characteristic stores for a general geometric tolerance is enough to explain it
/// later, without the tables: the derivation survives JSON and gives the same text.
#[test]
fn a_stored_geometric_derivation_explains_itself() {
    use dimo_core::derivation::{GeometricLength, ToleranceDerivation};
    use dimo_core::geometric::GeometricSymbol;

    let tables = common::all_tables();
    let length = Some(d("80"));
    let found = general_geometric(
        &tables,
        ISO_2768_2,
        "K",
        GeometricCharacteristic::Perpendicularity,
        length,
    )
    .unwrap();
    let derivation = found.derivation(length);
    assert_eq!(derivation.draft, found.draft);
    let geometric = derivation.geometric.unwrap();
    assert_eq!(geometric.symbol, GeometricSymbol::Perpendicularity);
    assert_eq!(geometric.length_of, GeometricLength::ShorterSide);
    assert_eq!(geometric.length, length);
    assert_eq!(geometric.zone, found.value);
    let DerivationRule::General { lookup } = &derivation.rule else {
        panic!("{:?}", derivation.rule);
    };
    assert_eq!(
        (
            lookup.table.id.as_str(),
            lookup.part.as_str(),
            lookup.class.as_str()
        ),
        (ISO_2768_2, "perpendicularity", "K")
    );

    let json = serde_json::to_string(&derivation).unwrap();
    let stored: ToleranceDerivation = serde_json::from_str(&json).unwrap();
    assert_eq!(stored, derivation);
    for language in [Language::En, Language::De] {
        let text = explain(&stored, &ExplainValues::default(), language);
        assert_eq!(text, explain_geometric(&found, length, language));
        assert!(text.contains("0.4 mm") || text.contains("0,4 mm"), "{text}");
    }

    // Every characteristic of the tables has a frame symbol and maps back.
    for characteristic in GeometricCharacteristic::ALL {
        assert_eq!(
            GeometricCharacteristic::of_symbol(characteristic.symbol()),
            Some(characteristic)
        );
    }
    assert_eq!(
        GeometricCharacteristic::of_symbol(GeometricSymbol::Position),
        None
    );
}
