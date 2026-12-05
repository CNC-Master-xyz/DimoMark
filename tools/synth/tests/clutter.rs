//! A.2: the clutter option of the generator (neighbouring dimensions, a hole callout in three
//! text objects, text that is no dimension). Without the option the output of a seed stays
//! what it was.

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.

use dimo_core::characteristic::{CharacteristicKind, ToleranceRule};
use dimo_core::truth::TruthFile;
use dimo_synth::{DistractorKind, Options, generate, generate_with};

const CLUTTER: Options = Options {
    layout: false,
    clutter: true,
};

#[test]
fn clutter_keeps_the_callouts_and_adds_truth() {
    for seed in [1, 7, 23] {
        let plain = generate(seed, 15).unwrap();
        let a = generate_with(seed, 15, CLUTTER).unwrap();
        let b = generate_with(seed, 15, CLUTTER).unwrap();
        assert_eq!(a.pdf, b.pdf);
        assert_eq!(a.truth_json, b.truth_json);
        assert_eq!(a.name, format!("synth_clutter_{seed}"));
        assert_ne!(a.pdf, plain.pdf);
        assert_eq!(plain.distractors.len(), 0);

        // The callouts are the same, the extras follow them.
        let callouts = plain.truth.characteristics.len();
        assert_eq!(a.forms, plain.forms);
        assert_eq!(
            a.truth.characteristics[..callouts],
            plain.truth.characteristics[..]
        );
        let extras = &a.truth.characteristics[callouts..];
        // Three hole callouts on a sheet of 15 cells, and at least one neighbour dimension.
        let holes: Vec<_> = extras
            .iter()
            .filter(|c| c.kind == CharacteristicKind::Diameter)
            .collect();
        assert_eq!(holes.len(), 3, "seed {seed}");
        assert!(extras.len() > holes.len(), "seed {seed}");
        for c in extras {
            assert_eq!(c.tolerance_rule, Some(ToleranceRule::General));
            assert!(c.upper_limit > c.nominal && c.lower_limit < c.nominal);
            assert_eq!(c.region.angle, 0.0);
        }
        for hole in holes {
            assert!(
                hole.requirement_text.ends_with(" THRU"),
                "{}",
                hole.requirement_text
            );
            assert!(
                hole.requirement_text.contains("X Ø"),
                "{}",
                hole.requirement_text
            );
        }
        // Ids are unique and the written truth file is valid.
        let truth = TruthFile::from_json_str(&a.truth_json).unwrap();
        assert_eq!(truth, a.truth);
        let mut ids: Vec<&str> = truth
            .characteristics
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), truth.characteristics.len());

        // Nine distractors: three free numbers, three roughness values, three view labels.
        assert_eq!(a.distractors.len(), 9, "seed {seed}");
        let count = |kinds: &[DistractorKind]| {
            a.distractors
                .iter()
                .filter(|d| kinds.contains(&d.kind))
                .count()
        };
        assert_eq!(count(&[DistractorKind::FreeNumber]), 3);
        assert_eq!(count(&[DistractorKind::ViewLabel]), 3);
        assert_eq!(
            count(&[
                DistractorKind::RoughnessValue,
                DistractorKind::RoughnessWithParameter
            ]),
            3
        );
    }
}

#[test]
fn clutter_and_layout_combine() {
    let both = generate_with(
        3,
        15,
        Options {
            layout: true,
            clutter: true,
        },
    )
    .unwrap();
    assert_eq!(both.name, "synth_layout_clutter_3");
    assert!(both.layout.is_some());
    assert_eq!(both.distractors.len(), 9);
    assert!(both.truth.characteristics.len() > 15);
}
