//! Feature control frames as text (FR-REC-06, FR-CHR-03, spec 08 stages 4 and 6): table
//! driven forms, error positions, and property tests (generate, print, parse back).

#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.

use dimo_core::geometric::{
    DatumModifier, DatumReference, FrameKind, FrameSegment, GeometricFrame, GeometricSymbol,
    ToleranceModifier, ZoneShape,
};
use dimo_notation::{
    frame_to_canonical, join_frame_cells, parse_datum_label, parse_frame, parse_frame_cells,
};
use proptest::prelude::*;
use rust_decimal::Decimal;

fn parse(text: &str) -> GeometricFrame {
    match parse_frame(text) {
        Ok(frame) => frame,
        Err(error) => panic!("{text:?} does not parse: {error}"),
    }
}

fn dec(text: &str) -> Option<Decimal> {
    Some(Decimal::from_str_exact(text).unwrap())
}

/// Input text and its canonical print.
const FORMS: &[(&str, &str)] = &[
    // Symbols as characters and as words
    ("⏤|0.1", "⏤|0.1"),
    ("⏥|0.05", "⏥|0.05"),
    ("○|0.02", "○|0.02"),
    ("⌭|0.02", "⌭|0.02"),
    ("⌒|0.1|A", "⌒|0.1|A"),
    ("⌓|0.1|A|B", "⌓|0.1|A|B"),
    ("∥|0.05|A", "∥|0.05|A"),
    ("⟂|0.05|A", "⟂|0.05|A"),
    ("⊥|0.05|A", "⟂|0.05|A"),
    ("∠|0.1|A", "∠|0.1|A"),
    ("⌖|0.1|A|B|C", "⌖|0.1|A|B|C"),
    ("◎|Ø0.05|A", "◎|Ø0.05|A"),
    ("⌯|0.1|A", "⌯|0.1|A"),
    ("↗|0.05|A-B", "↗|0.05|A-B"),
    ("⌰|0.05|A-B", "⌰|0.05|A-B"),
    ("FLAT 0.05", "⏥|0.05"),
    ("flatness 0,05", "⏥|0.05"),
    ("STR 0.1", "⏤|0.1"),
    ("CIRC .02", "○|0.02"),
    ("CYL 0.02", "⌭|0.02"),
    ("PROFILE OF A LINE 0.1 A", "⌒|0.1|A"),
    ("SURFACE PROFILE 0.1 A B", "⌓|0.1|A|B"),
    ("// 0.05 A", "∥|0.05|A"),
    ("PAR|0.05|A", "∥|0.05|A"),
    ("PERP 0.05 A", "⟂|0.05|A"),
    ("ANG 0.1 A", "∠|0.1|A"),
    ("POS 0.1 A B C", "⌖|0.1|A|B|C"),
    ("POSITION|0.1|A", "⌖|0.1|A"),
    ("CONC DIA 0.05 A", "◎|Ø0.05|A"),
    ("SYM 0.1 A", "⌯|0.1|A"),
    ("RUNOUT 0.05 A-B", "↗|0.05|A-B"),
    ("TOTAL RUNOUT 0.05 A-B", "⌰|0.05|A-B"),
    // Zone signs
    ("⌖|⌀0.05|A", "⌖|Ø0.05|A"),
    ("⌖|ø 0.05|A", "⌖|Ø0.05|A"),
    ("⌖|SØ0.1|A", "⌖|SØ0.1|A"),
    ("⌖ S⌀0.1 A", "⌖|SØ0.1|A"),
    ("⌖ dia0.1 A", "⌖|Ø0.1|A"),
    // Modifiers of the tolerance
    ("⌖|Ø0.05 Ⓜ|A|B Ⓜ|C", "⌖|Ø0.05 Ⓜ|A|B Ⓜ|C"),
    ("⌖|Ø0.05Ⓜ|A|BⓂ|C", "⌖|Ø0.05 Ⓜ|A|B Ⓜ|C"),
    ("POS DIA 0.05 (M) A B(M) C", "⌖|Ø0.05 Ⓜ|A|B Ⓜ|C"),
    ("POS DIA 0.05 MMC A B MMC C", "⌖|Ø0.05 Ⓜ|A|B Ⓜ|C"),
    ("⌖|0.1 Ⓛ|A Ⓛ", "⌖|0.1 Ⓛ|A Ⓛ"),
    ("⌖|0.1 (l)|A (L)", "⌖|0.1 Ⓛ|A Ⓛ"),
    ("⌖|0.1 Ⓢ|A Ⓢ", "⌖|0.1 Ⓢ|A Ⓢ"),
    ("⌖|0.1 RFS|A RFS", "⌖|0.1 Ⓢ|A Ⓢ"),
    ("⌖|Ø0.1 Ⓜ Ⓡ|A", "⌖|Ø0.1 Ⓜ Ⓡ|A"),
    ("⌖|Ø0.2 Ⓟ 10|A|B", "⌖|Ø0.2 Ⓟ 10|A|B"),
    ("⌖|Ø0.2 Ⓟ10 Ⓜ|A", "⌖|Ø0.2 Ⓟ Ⓜ 10|A"),
    ("○|0.5 Ⓕ", "○|0.5 Ⓕ"),
    ("∥|0.1 Ⓣ|A", "∥|0.1 Ⓣ|A"),
    ("⌓|0.4 Ⓤ 0.1|A", "⌓|0.4 Ⓤ 0.1|A"),
    ("⌖|Ø0.1 <ST>|A", "⌖|Ø0.1 ST|A"),
    ("⌓|0.2 CF|A", "⌓|0.2 CF|A"),
    ("⏥|0.1 CZ", "⏥|0.1 CZ"),
    ("⌖|0.1 SZ|A", "⌖|0.1 SZ|A"),
    ("⏤|0.1/100", "⏤|0.1 /100"),
    ("⟂|0.05 ACS|A", "⟂|0.05 ACS|A"),
    ("⏥|0.1 NC", "⏥|0.1 NC"),
    // Datum references
    ("⌖|0.1|A ▷", "⌖|0.1|A ▷"),
    ("⌖|0.1|A (>)", "⌖|0.1|A ▷"),
    ("⌖|0.1|A1|B", "⌖|0.1|A1|B"),
    ("⌖ 0.1 A-B C", "⌖|0.1|A-B|C"),
    ("⌖|0.1|AB", "⌖|0.1|AB"),
    // Borders, spaces, an unread value
    ("|⌖|Ø0.1|A|", "⌖|Ø0.1|A"),
    ("  ⌖ | Ø 0.1 | A |B  ", "⌖|Ø0.1|A|B"),
    ("⌖Ø0.1|A", "⌖|Ø0.1|A"),
    ("⌖|?|A", "⌖|?|A"),
    ("⌖ ? A", "⌖|?|A"),
    ("⌖|Ø?|A", "⌖|Ø?|A"),
    ("⏥|0.050", "⏥|0.050"),
    // Composite and multi-segment frames
    ("⌖|Ø0.5|A|B ; Ø0.1|A", "⌖|Ø0.5|A|B ; Ø0.1|A"),
    ("⌖|Ø0.5|A|B\n|Ø0.1|A|", "⌖|Ø0.5|A|B ; Ø0.1|A"),
    ("POS DIA 0.5 A B; DIA 0.1 A", "⌖|Ø0.5|A|B ; Ø0.1|A"),
    ("⌖|0.2|A ; ⟂|0.05|A", "⌖|0.2|A ; ⟂|0.05|A"),
    ("⌖|0.2|A\r\n⌖|0.05|A", "⌖|0.2|A ; ⌖|0.05|A"),
    ("⌖|0.5|A ; 0.2|A ; 0.1", "⌖|0.5|A ; 0.2|A ; 0.1"),
];

#[test]
fn forms_parse_to_their_canonical_print() {
    for (text, canonical) in FORMS {
        let frame = parse(text);
        assert_eq!(frame.validate(), Ok(()), "{text:?}");
        assert_eq!(&frame_to_canonical(&frame), canonical, "{text:?}");
        assert_eq!(parse(canonical), frame, "{text:?}: canonical parses back");
    }
}

#[test]
fn fields_of_a_position_frame() {
    let frame = parse("⌖|Ø0.05 Ⓜ Ⓟ 12|A|B Ⓜ|C-D");
    assert_eq!(frame.kind, FrameKind::Single);
    let s = &frame.segments[0];
    assert_eq!(s.symbol, GeometricSymbol::Position);
    assert_eq!(s.zone_shape, ZoneShape::Diameter);
    assert_eq!(s.tolerance, dec("0.05"));
    assert_eq!(
        s.modifiers,
        [
            ToleranceModifier::MaximumMaterial,
            ToleranceModifier::ProjectedZone
        ]
    );
    assert_eq!(s.extra, ["12"]);
    assert_eq!(
        s.primary,
        Some(DatumReference {
            label: "A".into(),
            modifiers: vec![]
        })
    );
    assert_eq!(
        s.secondary,
        Some(DatumReference {
            label: "B".into(),
            modifiers: vec![DatumModifier::MaximumMaterial]
        })
    );
    assert_eq!(s.tertiary.as_ref().map(|d| d.label.as_str()), Some("C-D"));
}

// FR-CHR-03: a lower segment without a symbol shares the one above (composite); with its own
// symbol the frame is multi-segment, also when the symbols are equal.
#[test]
fn composite_and_multi_segment() {
    let composite = parse("⌖|Ø0.5|A|B ; Ø0.1|A");
    assert_eq!(composite.kind, FrameKind::Composite);
    assert_eq!(composite.segments.len(), 2);
    assert_eq!(composite.segments[1].symbol, GeometricSymbol::Position);
    assert_eq!(composite.segments[1].tolerance, dec("0.1"));
    assert!(composite.segments[1].secondary.is_none());

    let multi = parse("⌖|0.2|A ; ⟂|0.05|A");
    assert_eq!(multi.kind, FrameKind::MultiSegment);
    assert_eq!(multi.segments[1].symbol, GeometricSymbol::Perpendicularity);
    assert_eq!(parse("⌖|0.2|A ; ⌖|0.05|A").kind, FrameKind::MultiSegment);
}

// Spec 08 stage 4: the cell texts of a drawn frame.
#[test]
fn cells_of_a_drawn_frame() {
    let rows = vec![vec!["⌖", "Ø0.5 Ⓜ", "A", "B"], vec!["Ø0.1", "A"]];
    assert_eq!(join_frame_cells(&rows), "|⌖|Ø0.5 Ⓜ|A|B| ; |Ø0.1|A|");
    let frame = parse_frame_cells(&rows).unwrap();
    assert_eq!(frame_to_canonical(&frame), "⌖|Ø0.5 Ⓜ|A|B ; Ø0.1|A");
    // One cell only: a symbol without a tolerance is an error, not a frame.
    assert!(parse_frame_cells(&[vec!["⌖"]]).is_err());
    assert!(parse_frame_cells::<&str>(&[]).is_err());
    // A tolerance cell that holds a word like a datum stays one cell.
    let frame = parse_frame_cells(&[vec!["⏥", "0.1 AB"]]).unwrap();
    assert_eq!(frame.segments[0].extra, ["AB"]);
    assert!(frame.segments[0].primary.is_none());
}

#[test]
fn datum_feature_labels() {
    assert_eq!(parse_datum_label(" A "), Some("A".to_owned()));
    assert_eq!(parse_datum_label("AB"), Some("AB".to_owned()));
    for text in ["", "a", "A1", "ABC", "25", "A-B"] {
        assert_eq!(parse_datum_label(text), None, "{text:?}");
    }
}

/// Text, error position in bytes, and a part of the expected text.
const ERRORS: &[(&str, usize, &str)] = &[
    ("", 0, "feature control frame"),
    ("   ", 0, "feature control frame"),
    ("0.1|A", 0, "symbol"),
    ("BREAK ALL SHARP EDGES", 0, "symbol"),
    ("Ø30 H7", 0, "symbol"),
    ("⌖", 3, "tolerance value"),
    ("⌖|", 4, "tolerance value"),
    ("⌖|A|B", 4, "tolerance value"),
    ("⌖ A", 4, "tolerance value"),
    ("⌖|0|A", 4, "above zero"),
    ("⌖|0.1||B", 8, "datum letter"),
    ("⌖|0.1|a", 8, "datum letter"),
    ("⌖|0.1|A x", 10, "datum modifier"),
    ("⌖|0.1|A|B|C|D", 14, "three datum"),
    ("⌖|0.2|A ; 0.1 ; ⟂|0.1", 12, "multi-segment"),
];

#[test]
fn errors_have_positions() {
    for (text, position, expected) in ERRORS {
        let error = parse_frame(text).unwrap_err();
        assert_eq!(error.position, *position, "{text:?}: {error}");
        assert!(
            error.expected.contains(expected),
            "{text:?}: {:?}",
            error.expected
        );
    }
    let nine = vec!["⏥|0.1"; 9].join(";");
    assert!(parse_frame(&nine).unwrap_err().expected.contains("eight"));
}

// A dimension callout is not a frame and a frame is not a callout: the two grammars never
// both accept a text, so a reader can try one after the other.
#[test]
fn frames_and_callouts_do_not_overlap() {
    for (text, _) in FORMS {
        assert!(
            dimo_notation::parse_callout(text).is_err(),
            "{text:?} parses as a callout"
        );
    }
    for text in [
        "Ø30 H7 +0.0203 -0",
        "4X Ø6.6 THRU",
        "(42)",
        "M8x1.25-6H",
        "R5",
        "C1",
        "12",
    ] {
        assert!(parse_frame(text).is_err(), "{text:?} parses as a frame");
    }
}

// ---------------------------------------------------------------------------------------------
// Properties

const CASES: u32 = 5_000;

fn symbol() -> impl Strategy<Value = GeometricSymbol> {
    prop::sample::select(
        dimo_notation::frame::SYMBOL_CHARS
            .iter()
            .map(|(s, _)| *s)
            .collect::<Vec<_>>(),
    )
}

fn tolerance_modifier() -> impl Strategy<Value = ToleranceModifier> {
    use ToleranceModifier as M;
    prop::sample::select(vec![
        M::MaximumMaterial,
        M::LeastMaterial,
        M::RegardlessOfFeatureSize,
        M::Reciprocity,
        M::ProjectedZone,
        M::FreeState,
        M::TangentPlane,
        M::UnequallyDisposed,
        M::Statistical,
        M::ContinuousFeature,
        M::CommonZone,
        M::SeparateZones,
    ])
}

fn datum() -> impl Strategy<Value = DatumReference> {
    use DatumModifier as M;
    let label = prop_oneof![
        3 => "[A-Z]",
        1 => "[A-Z]{2}",
        1 => "[A-Z]-[A-Z]",
        1 => "[A-Z][1-9]",
    ];
    let modifier = prop::sample::select(vec![
        M::MaximumMaterial,
        M::LeastMaterial,
        M::RegardlessOfFeatureSize,
        M::Translation,
    ]);
    (label, prop::collection::vec(modifier, 0..=2))
        .prop_map(|(label, modifiers)| DatumReference { label, modifiers })
}

/// A segment body; the symbol is set by the caller.
fn segment() -> impl Strategy<Value = FrameSegment> {
    let zone = prop_oneof![
        3 => Just(ZoneShape::Width),
        2 => Just(ZoneShape::Diameter),
        1 => Just(ZoneShape::SphericalDiameter),
    ];
    let value = proptest::option::weighted(
        0.95,
        (1i64..1_000_000, 0u32..=4).prop_map(|(m, s)| Decimal::new(m, s)),
    );
    let extra = prop::sample::select(vec!["10", "25", "0.1", "ACS", "NC", "LE", "/100", "2x"]);
    (
        zone,
        value,
        prop::collection::vec(tolerance_modifier(), 0..=3),
        prop::collection::vec(extra, 0..=2),
        prop::collection::vec(datum(), 0..=3),
    )
        .prop_map(|(zone_shape, tolerance, modifiers, extra, datums)| {
            let mut datums = datums.into_iter();
            FrameSegment {
                symbol: GeometricSymbol::Position,
                zone_shape,
                tolerance,
                modifiers,
                extra: extra.into_iter().map(str::to_owned).collect(),
                primary: datums.next(),
                secondary: datums.next(),
                tertiary: datums.next(),
            }
        })
}

fn frame() -> impl Strategy<Value = GeometricFrame> {
    let single = (symbol(), segment())
        .prop_map(|(symbol, s)| GeometricFrame::single(FrameSegment { symbol, ..s }));
    let composite =
        (symbol(), prop::collection::vec(segment(), 2..=4)).prop_map(|(symbol, segments)| {
            GeometricFrame {
                kind: FrameKind::Composite,
                segments: segments
                    .into_iter()
                    .map(|s| FrameSegment { symbol, ..s })
                    .collect(),
            }
        });
    let multi =
        prop::collection::vec((symbol(), segment()), 2..=4).prop_map(|segments| GeometricFrame {
            kind: FrameKind::MultiSegment,
            segments: segments
                .into_iter()
                .map(|(symbol, s)| FrameSegment { symbol, ..s })
                .collect(),
        });
    prop_oneof![4 => single, 1 => composite, 1 => multi]
}

/// Characters that occur in frames, so random strings reach deep into the grammar.
const ALPHABET: &[char] = &[
    '0', '1', '5', '.', ',', '|', ';', '\n', ' ', '?', '⌖', '⏥', '⟂', '∥', 'Ø', '⌀', 'S', 'Ⓜ', 'Ⓛ',
    'Ⓟ', '(', ')', 'M', 'L', 'A', 'B', 'C', '-', '▷', 'P', 'O', 'D', 'I', '/', '<', '>', 'T', 'x',
    'é',
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    /// Generated frames are valid, print and parse back equal, and the print is stable.
    #[test]
    fn canonical_print_round_trips(f in frame()) {
        prop_assert_eq!(f.validate(), Ok(()));
        let text = frame_to_canonical(&f);
        let parsed = parse_frame(&text);
        prop_assert!(parsed.is_ok(), "{text:?}: {parsed:?}");
        let parsed = parsed.unwrap();
        prop_assert_eq!(&parsed, &f, "text {:?}", text);
        prop_assert_eq!(frame_to_canonical(&parsed), text);
    }

    /// The cells of a generated frame, as a drawn frame gives them, parse to the same frame.
    #[test]
    fn cells_round_trip(f in frame()) {
        let text = frame_to_canonical(&f);
        let rows: Vec<Vec<&str>> = text
            .split(" ; ")
            .map(|row| row.split('|').collect())
            .collect();
        prop_assert_eq!(parse_frame_cells(&rows), Ok(f));
    }

    /// Arbitrary strings never panic; errors point to a char boundary inside the text, and
    /// whatever parses is valid.
    #[test]
    fn arbitrary_strings_never_panic(text in any::<String>()) {
        match parse_frame(&text) {
            Ok(frame) => prop_assert_eq!(frame.validate(), Ok(())),
            Err(e) => {
                prop_assert!(e.position <= text.len());
                prop_assert!(text.is_char_boundary(e.position));
            }
        }
    }

    /// Strings from the frame alphabet never panic.
    #[test]
    fn frame_like_strings_never_panic(
        chars in prop::collection::vec(prop::sample::select(ALPHABET), 0..28)
    ) {
        let text: String = chars.into_iter().collect();
        match parse_frame(&text) {
            Ok(frame) => prop_assert_eq!(frame.validate(), Ok(())),
            Err(e) => prop_assert!(text.is_char_boundary(e.position)),
        }
    }

    /// Valid frames with one character removed or inserted never panic.
    #[test]
    fn damaged_frames_never_panic(
        f in frame(),
        cut in any::<prop::sample::Index>(),
        insert in prop::sample::select(ALPHABET),
        remove in any::<bool>(),
    ) {
        let mut chars: Vec<char> = frame_to_canonical(&f).chars().collect();
        let at = cut.index(chars.len() + 1);
        if remove && at < chars.len() {
            chars.remove(at);
        } else {
            chars.insert(at, insert);
        }
        let text: String = chars.into_iter().collect();
        match parse_frame(&text) {
            Ok(frame) => prop_assert_eq!(frame.validate(), Ok(())),
            Err(e) => prop_assert!(text.is_char_boundary(e.position)),
        }
    }
}
