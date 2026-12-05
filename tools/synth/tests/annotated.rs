//! A.3: the annotated documents of the generator (frames, basic dimensions, notes, flags) are
//! deterministic, carry their truth, and leave the plain generator alone.

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.

use std::collections::BTreeSet;

use dimo_core::geometric::FrameKind;
use dimo_synth::{generate, generate_annotated};

#[test]
fn annotated_documents_are_deterministic() {
    let a = generate_annotated(7);
    let b = generate_annotated(7);
    assert_eq!(a, b);
    assert_eq!(a.name, "synth_annotated_7");
    assert_ne!(a.pdf, generate_annotated(8).pdf);
    assert_ne!(a.pdf, generate(7, 12).unwrap().pdf);
    assert!(a.pdf.starts_with(b"%PDF-1.4"));
    assert!(a.truth_json.ends_with('\n'));
}

#[test]
fn the_truth_holds_valid_frames_notes_and_flags() {
    let mut kinds = BTreeSet::new();
    let mut symbols = BTreeSet::new();
    let (mut drawn, mut turned) = (0, 0);
    for seed in 1..=40 {
        let drawing = generate_annotated(seed);
        assert_eq!(drawing.sheets.len(), 2);
        let json: serde_json::Value = serde_json::from_str(&drawing.truth_json).unwrap();
        assert_eq!(json["format_version"], 1);
        assert_eq!(json["seed"], seed);
        let first = &drawing.sheets[0];
        assert_eq!(
            json["sheets"][0]["frames"].as_array().unwrap().len(),
            first.frames.len()
        );
        for sheet in &drawing.sheets {
            for frame in &sheet.frames {
                assert_eq!(frame.frame.validate(), Ok(()), "seed {seed}");
                assert!(frame.region.is_valid());
                kinds.insert(format!("{:?}", frame.frame.kind));
                symbols.insert(format!("{:?}", frame.frame.segments[0].symbol));
                drawn += usize::from(frame.drawn_symbol);
                turned += usize::from(frame.region.angle != 0.0);
                if frame.frame.kind != FrameKind::Single {
                    assert_eq!(frame.frame.segments.len(), 2);
                }
            }
        }
        // One frame hangs below a dimension, one note number stands in a flag, and that flag
        // stands next to a dimension.
        assert_eq!(
            first
                .frames
                .iter()
                .filter(|f| f.attached_to.is_some())
                .count(),
            1
        );
        let flagged: Vec<u32> = first
            .notes
            .iter()
            .filter(|n| n.flagged)
            .map(|n| n.number)
            .collect();
        assert_eq!(flagged.len(), 1);
        assert_eq!(first.flags.len(), 1);
        assert_eq!(first.flags[0].number, flagged[0]);
        assert!(first.flags[0].attached_to.is_some());
        assert_eq!(first.basic_dimensions.len(), 3);
        // Sheet 2: a flag of a plain note of sheet 1 and a flag without a note.
        let second = &drawing.sheets[1];
        assert_eq!(second.notes.len(), 0);
        assert_eq!(second.flags.len(), 2);
        assert!(
            first
                .notes
                .iter()
                .any(|n| n.number == second.flags[0].number && !n.flagged)
        );
        assert_eq!(second.flags[1].note_sheet, None);
        assert!(
            first
                .notes
                .iter()
                .all(|n| n.number != second.flags[1].number)
        );
    }
    assert_eq!(kinds.len(), 3, "{kinds:?}");
    assert!(symbols.len() >= 10, "{symbols:?}");
    assert_eq!(drawn, 13);
    assert_eq!(turned, 40);
}
