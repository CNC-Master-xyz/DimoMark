//! Table driven tests from `data/tolerances/*.test.toml` (D-43, FR-TOL-02, FR-TOL-03, FR-TOL-04,
//! FR-TOL-05).
//!
//! Every table file has a test vector file and every vector must pass. The tables are read from
//! the folder, so drafts are tested in every build (a release build leaves them out, ADR 0011).
//! The vectors were drafted by the agent (`derived_by = "agent"`); the owner sets
//! `checked_by_owner` for the whole file after comparing them with his Tabellenbuch. A verified
//! table needs a checked vector file.

#![allow(clippy::unwrap_used)] // Test crate; rust.md allows unwrap in tests.

mod common;

use std::fs;

use dimo_core::decimal::parse_decimal;
use dimo_tolerance::load::{SHIPPED, is_table_file_name};
use dimo_tolerance::{AppliesTo, DRAFT_TABLES_INCLUDED, GeometricCharacteristic, Table, TableSet};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct VectorFile {
    table: String,
    /// Set by the owner for the whole file (D-43); only read here.
    checked_by_owner: bool,
    #[serde(default)]
    general: Vec<GeneralVector>,
    #[serde(default)]
    geometric: Vec<GeometricVector>,
    #[serde(default)]
    fit: Vec<FitVector>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GeneralVector {
    applies_to: AppliesTo,
    /// Workpiece thickness in mm, for tables by thickness (FR-TOL-05).
    #[serde(default)]
    thickness: Option<String>,
    class: String,
    size: String,
    /// Expected tolerance, or `-` for no value.
    value: String,
    derived_by: String,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GeometricVector {
    characteristic: GeometricCharacteristic,
    class: String,
    /// The length that selects the row; absent where the value holds for any length.
    #[serde(default)]
    size: Option<String>,
    /// Expected width of the tolerance zone in mm, or `-` for no value.
    value: String,
    derived_by: String,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FitVector {
    fit: String,
    nominal: String,
    /// Expected upper deviation in mm, or `-` for no value.
    upper: String,
    /// Expected lower deviation in mm, or `-` for no value.
    lower: String,
    derived_by: String,
    #[serde(default)]
    note: Option<String>,
}

fn normalized(text: &str) -> String {
    if text == "-" {
        return text.to_owned();
    }
    parse_decimal(text).unwrap().normalize().to_string()
}

fn vector_files() -> Vec<(String, VectorFile)> {
    common::files_with_suffix(".test.toml")
        .into_iter()
        .map(|name| {
            let text = fs::read_to_string(common::tables_dir().join(&name)).unwrap();
            let file: VectorFile = toml::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            (name, file)
        })
        .collect()
}

fn derived_by_is_known(name: &str, derived_by: &str) {
    assert!(
        matches!(derived_by, "agent" | "owner"),
        "{name}: derived_by must be agent or owner"
    );
}

/// D-43, ADR 0011: the build holds every table file in a development build and exactly the
/// verified ones in a release build. `build.rs` reads the status with the line rule of the
/// release gate script; here the parsed header must agree with it.
#[test]
fn shipped_list_is_the_folder_without_drafts_in_a_release_build() {
    let mut expected = Vec::new();
    for name in common::files_with_suffix(".toml") {
        if !is_table_file_name(&name) {
            continue;
        }
        let text = fs::read_to_string(common::tables_dir().join(&name)).unwrap();
        let table = Table::parse(&name, &text).unwrap();
        assert_eq!(
            format!("{}.toml", table.id()),
            name,
            "a table file is named after its id"
        );
        if DRAFT_TABLES_INCLUDED || !table.is_draft() {
            expected.push(name);
        }
    }
    let shipped: Vec<&str> = SHIPPED.iter().map(|s| s.file_name).collect();
    assert_eq!(shipped, expected);
    for s in SHIPPED {
        let disk = fs::read_to_string(common::tables_dir().join(s.file_name)).unwrap();
        assert_eq!(disk, s.text, "{} is stale in the build", s.file_name);
    }
    let set = TableSet::shipped().unwrap();
    assert_eq!(set.drafts().count() > 0, {
        DRAFT_TABLES_INCLUDED && common::all_tables().drafts().count() > 0
    });
}

/// The tables a release needs are named in `build.rs` and in the release gate script. Both
/// lists must be the same, and the tables must exist.
#[test]
fn required_tables_are_the_same_in_the_build_script_and_the_gate() {
    let root = common::repo_root();
    let build = fs::read_to_string(root.join("crates/dimo-tolerance/build.rs")).unwrap();
    let gate = fs::read_to_string(root.join("scripts/check-table-status.sh")).unwrap();
    assert!(build.contains(r#"const REQUIRED: &[&str] = &["iso-2768-1", "iso-286"];"#));
    assert!(gate.contains(r#"required="${DIMO_REQUIRED_TABLES-iso-2768-1 iso-286}""#));
    let all = common::all_tables();
    for id in ["iso-2768-1", "iso-286"] {
        assert!(all.get(id).is_some(), "{id}");
    }
}

#[test]
fn every_table_has_a_vector_file_named_after_it() {
    let set = common::all_tables();
    let files = vector_files();
    for table in set.tables() {
        let expected = format!("{}.test.toml", table.id());
        let file = files.iter().find(|(name, _)| *name == expected);
        let (_, file) = file.unwrap_or_else(|| panic!("missing {expected}"));
        assert_eq!(file.table, table.id());
        // D-43: a table is verified only together with its checked vectors.
        if !table.is_draft() {
            assert!(
                file.checked_by_owner,
                "{expected}: the table is verified, so the owner checks its vectors too"
            );
        }
    }
    assert_eq!(
        files.len(),
        set.tables().len(),
        "vector file without a table"
    );
}

#[test]
fn general_vectors_pass() {
    // FR-TOL-02, FR-TOL-05: general tolerances by size range and class, and by thickness.
    let set = common::all_tables();
    let mut failures = Vec::new();
    let mut count = 0;
    for (name, file) in vector_files() {
        let table = set.get(&file.table).unwrap();
        for v in &file.general {
            count += 1;
            derived_by_is_known(&name, &v.derived_by);
            let _ = &v.note;
            let size = parse_decimal(&v.size).unwrap();
            let thickness = v.thickness.as_deref().map(|t| parse_decimal(t).unwrap());
            let got = table
                .general_at(v.applies_to, &v.class, size, thickness)
                .map_or_else(|_| "-".to_owned(), |g| g.value.normalize().to_string());
            let want = normalized(&v.value);
            if got != want {
                failures.push(format!(
                    "{name}: {:?} {} at {} (thickness {:?}): expected {want}, got {got}",
                    v.applies_to, v.class, v.size, v.thickness
                ));
            }
        }
    }
    assert!(count > 0);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn geometric_vectors_pass() {
    // FR-TOL-03, FR-TOL-05: general geometric tolerances by characteristic, class and length.
    let set = common::all_tables();
    let mut failures = Vec::new();
    let mut count = 0;
    for (name, file) in vector_files() {
        let table = set.get(&file.table).unwrap();
        for v in &file.geometric {
            count += 1;
            derived_by_is_known(&name, &v.derived_by);
            let _ = &v.note;
            let size = v.size.as_deref().map(|s| parse_decimal(s).unwrap());
            let got = table
                .geometric(v.characteristic, &v.class, size)
                .map_or_else(|_| "-".to_owned(), |g| g.value.normalize().to_string());
            let want = normalized(&v.value);
            if got != want {
                failures.push(format!(
                    "{name}: {} {} at {:?}: expected {want}, got {got}",
                    v.characteristic, v.class, v.size
                ));
            }
        }
    }
    assert!(count > 0);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn fit_vectors_pass() {
    // FR-TOL-04: ISO fits expanded to limits, including range bounds and special cases.
    let set = common::all_tables();
    let mut failures = Vec::new();
    let mut count = 0;
    for (name, file) in vector_files() {
        let table = set.get(&file.table).unwrap();
        for v in &file.fit {
            count += 1;
            derived_by_is_known(&name, &v.derived_by);
            let _ = &v.note;
            let nominal = parse_decimal(&v.nominal).unwrap();
            let got = table.fit_limits(&v.fit, nominal).map_or_else(
                |_| ("-".to_owned(), "-".to_owned()),
                |l| {
                    (
                        l.upper.normalize().to_string(),
                        l.lower.normalize().to_string(),
                    )
                },
            );
            let want = (normalized(&v.upper), normalized(&v.lower));
            if got != want {
                failures.push(format!(
                    "{name}: {} at {}: expected {want:?}, got {got:?}",
                    v.fit, v.nominal
                ));
            }
        }
    }
    assert!(count > 0);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
