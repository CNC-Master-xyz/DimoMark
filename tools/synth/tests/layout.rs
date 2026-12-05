//! A.1: the layout option of the generator (frame, zone labels, title block with known truth).
//! Without the option the output of a seed stays what it was.

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.

use dimo_synth::{Options, generate, generate_with};

#[test]
fn without_the_option_the_output_is_unchanged() {
    for seed in [1, 7, 23] {
        let plain = generate(seed, 12).unwrap();
        let default = generate_with(seed, 12, Options::default()).unwrap();
        assert_eq!(plain.pdf, default.pdf);
        assert_eq!(plain.truth_json, default.truth_json);
        assert_eq!(plain.name, default.name);
        assert!(default.layout.is_none());
        assert!(default.layout_json.is_none());
    }
}

#[test]
fn layout_drawings_are_deterministic_and_carry_their_truth() {
    let options = Options {
        layout: true,
        ..Options::default()
    };
    let a = generate_with(7, 12, options).unwrap();
    let b = generate_with(7, 12, options).unwrap();
    assert_eq!(a.pdf, b.pdf);
    assert_eq!(a.layout_json, b.layout_json);
    assert_eq!(a.name, "synth_layout_7");
    assert_ne!(a.pdf, generate(7, 12).unwrap().pdf);
    assert_ne!(a.pdf, generate_with(8, 12, options).unwrap().pdf);

    let json: serde_json::Value = serde_json::from_str(a.layout_json.as_deref().unwrap()).unwrap();
    assert_eq!(json["format_version"], 1);
    let sheet = &json["sheets"][0];
    assert_eq!(sheet["kind"], "vector_text");
    let truth = a.layout.unwrap();
    assert_eq!(
        sheet["zone_grid"]["column_labels"]
            .as_array()
            .unwrap()
            .len(),
        truth.column_labels.len()
    );
    assert_eq!(
        sheet["zone_grid"]["row_labels"].as_array().unwrap().len(),
        truth.row_labels.len()
    );
    assert_eq!(
        sheet["fields"].as_array().unwrap().len(),
        truth.fields.len()
    );
    // Units, projection and scale are always drawn.
    for kind in ["units", "projection", "scale"] {
        assert!(truth.fields.iter().any(|(k, _)| k == kind), "{kind}");
    }
}

#[test]
fn the_fixed_seeds_vary_frame_grid_and_empty_fields() {
    let mut columns = std::collections::BTreeSet::new();
    let mut with_revision = 0;
    for seed in 1..=40 {
        let drawing = generate_with(
            seed,
            12,
            Options {
                layout: true,
                ..Options::default()
            },
        )
        .unwrap();
        let truth = drawing.layout.unwrap();
        columns.insert(truth.column_labels.len());
        if truth.fields.iter().any(|(k, _)| k == "revision") {
            with_revision += 1;
        }
    }
    assert!(columns.len() >= 2, "{columns:?}");
    assert!((1..40).contains(&with_revision), "{with_revision}");
}
