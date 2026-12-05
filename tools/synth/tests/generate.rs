//! T0.11: a generated drawing writes to disk, its truth validates against the committed schema
//! `docs/schema/truth.schema.json` and the `dimo-core` loader, and output is deterministic.

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.

use std::fs;
use std::path::{Path, PathBuf};

use dimo_core::characteristic::ToleranceRule;
use dimo_core::truth::TruthFile;
use dimo_synth::generate;
use sha2::{Digest, Sha256};

fn schema_path() -> PathBuf {
    Path::new(&std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("../../docs/schema/truth.schema.json")
}

fn validate(truth_json: &str) {
    let schema: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(schema_path()).unwrap()).unwrap();
    let mut schemas = boon::Schemas::new();
    let mut compiler = boon::Compiler::new();
    compiler
        .add_resource("urn:dimo:truth.schema.json", schema)
        .unwrap();
    let index = compiler
        .compile("urn:dimo:truth.schema.json", &mut schemas)
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(truth_json).unwrap();
    if let Err(error) = schemas.validate(&value, index) {
        panic!("truth does not match the schema: {error:#}");
    }
}

#[test]
fn generated_files_validate_against_the_schema_and_the_loader() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("synth_validate");
    fs::create_dir_all(&dir).unwrap();
    for seed in [1, 2, 3, 42] {
        let drawing = generate(seed, 15).unwrap();
        let pdf_path = dir.join(format!("{}.pdf", drawing.name));
        let truth_path = dir.join(format!("{}.truth.json", drawing.name));
        fs::write(&pdf_path, &drawing.pdf).unwrap();
        fs::write(&truth_path, &drawing.truth_json).unwrap();

        let truth_text = fs::read_to_string(&truth_path).unwrap();
        validate(&truth_text);
        let loaded = TruthFile::from_json_str(&truth_text).unwrap();
        assert_eq!(loaded, drawing.truth);
        assert_eq!(loaded.characteristics.len(), 15);

        let pdf = fs::read(&pdf_path).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert_eq!(
            format!("{:x}", Sha256::digest(&pdf)),
            loaded.drawing.sha256,
            "truth hash matches the PDF on disk"
        );
    }
}

#[test]
fn same_seed_gives_identical_bytes_and_other_seeds_differ() {
    let a = generate(7, 12).unwrap();
    let b = generate(7, 12).unwrap();
    assert_eq!(a.pdf, b.pdf);
    assert_eq!(a.truth_json, b.truth_json);
    assert_ne!(a.pdf, generate(8, 12).unwrap().pdf);
}

// T2.9: every form of the common callouts, decimal commas and every symbol occur.
#[test]
fn all_callout_forms_occur() {
    let mut rules = std::collections::BTreeSet::new();
    let mut forms = Vec::new();
    let mut texts = String::new();
    // The seeds of the box select evaluation (dimo-cli).
    for seed in 1..=40 {
        let drawing = generate(seed, 15).unwrap();
        assert_eq!(
            drawing.truth.tolerance_settings,
            Some(dimo_synth::tolerance_settings())
        );
        for (c, form) in drawing.truth.characteristics.iter().zip(drawing.forms) {
            rules.insert(format!("{:?}", c.tolerance_rule.unwrap()));
            texts.push_str(&c.requirement_text);
            texts.push(' ');
            if !forms.contains(&form) {
                forms.push(form);
            }
            if c.fit.is_some() {
                assert!(
                    matches!(
                        c.tolerance_rule,
                        Some(ToleranceRule::Fit | ToleranceRule::Explicit)
                    ),
                    "{}",
                    c.id
                );
                assert!(c.review_note.is_some(), "fit limits are drafts");
            }
            if c.tolerance_rule == Some(ToleranceRule::General) {
                assert!(c.review_note.is_some(), "general limits are drafts");
            }
        }
    }
    assert_eq!(forms.len(), dimo_synth::Form::ALL.len(), "{forms:?}");
    assert_eq!(
        rules.len(),
        4,
        "explicit, fit, general, no_tolerance_defined: {rules:?}"
    );
    for symbol in ['Ø', '±', '\u{2212}', '°', ',', '('] {
        assert!(texts.contains(symbol), "{symbol} is generated");
    }
    for fit in [" cd", " ef", " fg", " CD", " EF", " FG"] {
        assert!(texts.contains(fit), "{fit} is generated");
    }
}

#[test]
fn rejects_bad_count() {
    assert!(generate(1, 0).is_err());
    assert!(generate(1, 16).is_err());
}

/// A.20: revision B of a seed is deterministic, keeps every callout it does not edit, and
/// names its edits.
#[test]
fn revision_b_keeps_what_it_does_not_edit() {
    let a = generate(5, 12).unwrap();
    let (b, edits) = dimo_synth::generate_revision(5, 12).unwrap();
    assert_eq!(b.pdf, dimo_synth::generate_revision(5, 12).unwrap().0.pdf);
    assert_eq!(b.name, "synth_5_b");
    assert_ne!(a.pdf, b.pdf);
    validate(&b.truth_json);
    assert_eq!(edits.changed, ["c02"]);
    assert_eq!(edits.removed, ["c05"]);
    assert_eq!(edits.moved, ["c03", "c06", "c09", "c12"]);
    assert_eq!(edits.added, ["c13"]);
    let by_id =
        |file: &TruthFile, id: &str| file.characteristics.iter().find(|c| c.id == id).cloned();
    for c in &a.truth.characteristics {
        let other = by_id(&b.truth, &c.id);
        if edits.removed.contains(&c.id) {
            assert!(other.is_none());
            continue;
        }
        let other = other.unwrap();
        if edits.changed.contains(&c.id) {
            assert_ne!(other.requirement_text, c.requirement_text);
        } else if edits.moved.contains(&c.id) {
            assert_eq!(other.requirement_text, c.requirement_text);
            let (dx, dy) = dimo_synth::REVISION_SHIFT;
            assert!((other.region.center.x - c.region.center.x - dx).abs() < 0.02);
            assert!((other.region.center.y - c.region.center.y - dy).abs() < 0.02);
        } else {
            assert_eq!(other, *c, "unchanged");
        }
    }
    assert!(by_id(&b.truth, "c13").is_some());
    assert!(dimo_synth::generate_revision(5, 5).is_err());
}
