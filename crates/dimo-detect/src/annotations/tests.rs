use super::*;
use crate::interpret::CalloutOnly;
use dimo_core::geometric::{FrameKind, GeometricSymbol};
use dimo_core::proposal::LinkKind;
use dimo_core::sheet::SheetKind;
use dimo_core::{Environment, FixedEnvironment};
use dimo_pdf::LineSegment;
use rust_decimal::Decimal;

fn layout() -> SheetLayout {
    SheetLayout {
        kind: SheetKind::VectorText,
        frame: None,
        zone_grid: None,
        title_block: None,
        loose_fields: Vec::new(),
        tables: Vec::new(),
        views: Vec::new(),
    }
}

/// A 10 unit text with its box from `x`, `y` (top left), 5 units per character.
fn run(text: &str, x: f64, y: f64) -> TextRun {
    #[allow(clippy::cast_precision_loss)]
    let width = text.chars().count() as f64 * 5.0;
    TextRun {
        text: text.to_owned(),
        bbox: Rect::new(x, y, width, 10.0),
        rotation: 0.0,
        font_name: "Helvetica".to_owned(),
        font_size: 10.0,
    }
}

fn segment(x0: f64, y0: f64, x1: f64, y1: f64) -> LineSegment {
    LineSegment {
        from: Point { x: x0, y: y0 },
        to: Point { x: x1, y: y1 },
    }
}

/// A row of cells from `y` to `y + 14` with sides at `xs`.
fn row(segments: &mut Vec<LineSegment>, xs: &[f64], y: f64) {
    let (x0, x1) = (xs[0], xs[xs.len() - 1]);
    segments.push(segment(x0, y, x1, y));
    segments.push(segment(x0, y + 14.0, x1, y + 14.0));
    for &x in xs {
        segments.push(segment(x, y, x, y + 14.0));
    }
}

/// A triangle around a one digit text at `x`, `y`.
fn triangle(segments: &mut Vec<LineSegment>, x: f64, y: f64) {
    let points = [
        (x - 7.5, y + 12.0),
        (x + 12.5, y + 12.0),
        (x + 2.5, y - 8.0),
    ];
    for i in 0..3 {
        let (a, b) = (points[i], points[(i + 1) % 3]);
        segments.push(segment(a.0, a.1, b.0, b.1));
    }
}

fn detect(sheet: SheetId, runs: &[TextRun], segments: Vec<LineSegment>) -> SheetAnnotations {
    let paths = VectorPaths {
        segments,
        ..VectorPaths::default()
    };
    let (symbols, words) = (SymbolSets::shipped(), NoteWords::shipped());
    detect_annotations(
        SheetInput {
            sheet,
            runs,
            paths: &paths,
            layout: &layout(),
        },
        &AnnotationContext {
            interpreter: &CalloutOnly,
            drawing_unit: Unit::Mm,
            thickness: None,
            job_id: Some(7),
            symbols: &symbols,
            words: &words,
        },
    )
}

fn dec(text: &str) -> Option<Decimal> {
    text.parse().ok()
}

/// Sheet 1: a frame below a dimension, a basic dimension, a note list whose note 2 has its
/// number in a flag, a flag 2 next to a dimension and a flag 1 that stands alone.
fn first_sheet(sheet: SheetId) -> SheetAnnotations {
    let mut segments = Vec::new();
    row(&mut segments, &[100.0, 116.0, 160.0, 176.0], 50.0);
    row(&mut segments, &[298.0, 322.0], 50.0);
    triangle(&mut segments, 100.0, 424.0);
    triangle(&mut segments, 500.0, 200.0);
    triangle(&mut segments, 600.0, 300.0);
    let runs = [
        run("\u{2316}", 105.0, 52.0),               // 0
        run("Ø0.1", 120.0, 52.0),                   // 1
        run("A", 165.0, 52.0),                      // 2
        run("4X Ø6.6", 104.0, 38.0),                // 3: carries the frame
        run("25.4", 300.0, 52.0),                   // 4: basic
        run("NOTES:", 100.0, 400.0),                // 5
        run("1. DEBURR ALL EDGES", 100.0, 412.0),   // 6
        run("2", 100.0, 424.0),                     // 7: in a flag
        run("HARDEN TO 58 HRC", 120.0, 424.0),      // 8
        run("2", 500.0, 200.0),                     // 9: flag next to a dimension
        run("12.5 ±0.1", 520.0, 200.0),             // 10
        run("1", 600.0, 300.0),                     // 11: flag alone
        run("BREAK ALL SHARP EDGES", 300.0, 600.0), // 12: a statement
    ];
    detect(sheet, &runs, segments)
}

#[test]
fn a_sheet_gives_proposals_for_frames_basics_notes_and_statements() {
    let sheet = SheetId::from_uuid(FixedEnvironment::new().new_uuid());
    let found = first_sheet(sheet);
    let summary: Vec<(CharacteristicKind, &str, bool)> = found
        .proposals
        .iter()
        .map(|p| (p.kind, p.requirement_text.as_str(), p.inspect))
        .collect();
    assert_eq!(
        summary,
        [
            (CharacteristicKind::Geometric, "⌖|Ø0.1|A", true),
            (CharacteristicKind::Linear, "25.4", false),
            (CharacteristicKind::Note, "DEBURR ALL EDGES", true),
            (CharacteristicKind::FlagNote, "HARDEN TO 58 HRC", true),
            (CharacteristicKind::Note, "BREAK ALL SHARP EDGES", true),
        ]
    );
    for proposal in &found.proposals {
        assert_eq!(proposal.validate(), Ok(()), "{proposal:?}");
        assert_eq!(proposal.origin, Origin::AutoDetect);
        assert_eq!(proposal.source.sheet, sheet);
        assert_eq!(proposal.job_id, Some(7));
        assert_eq!(proposal.engines[0].name, ANNOTATION_ENGINE);
        assert!(proposal.confidence.is_some());
    }
    // FR-REC-06: the frame with its limits.
    let frame = &found.proposals[0];
    let geometric = frame
        .geometric
        .as_ref()
        .unwrap_or_else(|| panic!("no frame"));
    assert_eq!(geometric.kind, FrameKind::Single);
    assert_eq!(geometric.segments[0].symbol, GeometricSymbol::Position);
    assert_eq!(
        (frame.upper_limit, frame.lower_limit),
        (dec("0.1"), dec("0"))
    );
    assert_eq!(frame.unit, Some(Unit::Mm));
    assert_eq!(frame.role, DimensionRole::Normal);
    assert_eq!(
        frame
            .confidence
            .as_ref()
            .and_then(|c| c.field(ConfidenceField::Geometric)),
        Some(permille(900))
    );
    // FR-CHR-03: it hangs on the dimension text above it.
    assert_eq!(
        found.frame_attachments,
        [RunAttachment {
            proposal: 0,
            run: 3
        }]
    );
    // FR-CHR-08: the basic dimension is not inspected.
    let basic = &found.proposals[1];
    assert_eq!(
        (basic.role, basic.nominal),
        (DimensionRole::Basic, dec("25.4"))
    );
    // FR-CHR-06: note 2 has its number in a flag; two flags are uses.
    assert_eq!(
        found.numbered_notes,
        [
            NumberedNote {
                number: 1,
                proposal: 2,
                flagged: false
            },
            NumberedNote {
                number: 2,
                proposal: 3,
                flagged: true
            },
        ]
    );
    let uses: Vec<(u32, usize, Option<usize>)> = found
        .flag_uses
        .iter()
        .map(|f| (f.number, f.run, f.attached_run))
        .collect();
    assert_eq!(uses, [(2, 9, Some(10)), (1, 11, None)]);
    // The dimension texts 3 and 10 are left to the dimension detection.
    assert_eq!(found.claimed_runs, [0, 1, 2, 4, 5, 6, 7, 8, 9, 11, 12]);
    assert_eq!(found.variables, VariableLookup::None);
    assert!(!found.truncated);
}

// FR-CHR-06: flags are linked to their note on any sheet.
#[test]
fn flags_are_linked_across_sheets() {
    let mut env = FixedEnvironment::new();
    let (one, two) = (
        SheetId::from_uuid(env.new_uuid()),
        SheetId::from_uuid(env.new_uuid()),
    );
    let mut segments = Vec::new();
    triangle(&mut segments, 200.0, 200.0);
    triangle(&mut segments, 400.0, 200.0);
    let second = detect(
        two,
        &[run("2", 200.0, 200.0), run("9", 400.0, 200.0)],
        segments,
    );
    assert_eq!(second.proposals.len(), 0);
    let linked = link_annotations(&[first_sheet(one), second]);

    assert_eq!(linked.sheet_offsets, [0, 5]);
    assert_eq!(linked.proposals.len(), 7);
    // Flag 1 of sheet 1 and flag 2 of sheet 2 stand alone: a proposal each, with the text of
    // the note and a link to it.
    let alone: Vec<(CharacteristicKind, &str, SheetId)> = linked.proposals[5..]
        .iter()
        .map(|p| (p.kind, p.requirement_text.as_str(), p.source.sheet))
        .collect();
    assert_eq!(
        alone,
        [
            (CharacteristicKind::Note, "DEBURR ALL EDGES", one),
            (CharacteristicKind::Note, "HARDEN TO 58 HRC", two),
        ]
    );
    let link = |from, to, kind| ProposalLink { from, to, kind };
    assert_eq!(
        linked.flag_links,
        [
            link(5, 2, LinkKind::FlagNote),
            link(6, 3, LinkKind::FlagNote)
        ]
    );
    // A note a flag points at is a flag note.
    assert_eq!(linked.proposals[2].kind, CharacteristicKind::FlagNote);
    assert_eq!(linked.proposals[3].kind, CharacteristicKind::FlagNote);
    for proposal in &linked.proposals {
        assert_eq!(proposal.validate(), Ok(()));
    }
    // Flag 9 has no note.
    assert_eq!(linked.unmatched_flags.len(), 1);
    assert_eq!(
        (
            linked.unmatched_flags[0].sheet,
            linked.unmatched_flags[0].flag.number
        ),
        (1, 9)
    );
    assert_eq!(linked.unmatched_flags[0].candidates, 0);

    // The caller made proposals for the two dimension texts and put them first.
    let dimension_at = |at: SheetRun| match (at.sheet, at.run) {
        (0, 3) => Some(0),
        (0, 10) => Some(1),
        _ => None,
    };
    assert_eq!(
        linked.links(2, dimension_at),
        [
            link(7, 4, LinkKind::FlagNote),
            link(8, 5, LinkKind::FlagNote),
            // The frame is a part of `4X Ø6.6`.
            link(2, 0, LinkKind::Parent),
            // `12.5 ±0.1` carries flag 2.
            link(1, 5, LinkKind::FlagNote),
        ]
    );
    // Without dimension proposals only the links among the annotations remain.
    assert_eq!(linked.links(0, |_| None), linked.flag_links);
}

// When it is not clear which note a flag means, nothing is linked.
#[test]
fn a_flag_with_two_possible_notes_stays_unmatched() {
    let mut env = FixedEnvironment::new();
    let ids: Vec<SheetId> = (0..3).map(|_| SheetId::from_uuid(env.new_uuid())).collect();
    let notes = |sheet: SheetId, text: &str| {
        detect(
            sheet,
            &[run("NOTES", 100.0, 400.0), run(text, 100.0, 412.0)],
            Vec::new(),
        )
    };
    let mut segments = Vec::new();
    triangle(&mut segments, 200.0, 200.0);
    let flag = detect(ids[2], &[run("1", 200.0, 200.0)], segments);
    let linked = link_annotations(&[
        notes(ids[0], "1. FIRST SHEET NOTE"),
        notes(ids[1], "1. SECOND SHEET NOTE"),
        flag,
    ]);
    assert_eq!(linked.proposals.len(), 2);
    assert_eq!(linked.flag_links, []);
    assert_eq!(linked.unmatched_flags.len(), 1);
    assert_eq!(linked.unmatched_flags[0].candidates, 2);
    assert!(
        linked
            .proposals
            .iter()
            .all(|p| p.kind == CharacteristicKind::Note)
    );
}

// A frame whose symbol is drawn as line work is proposed without a frame, with the reason.
#[test]
fn an_unread_frame_is_a_proposal_with_a_parse_error() {
    let mut segments = Vec::new();
    row(&mut segments, &[100.0, 116.0, 160.0, 176.0], 50.0);
    // Line work in the symbol cell.
    segments.push(segment(104.0, 57.0, 112.0, 57.0));
    segments.push(segment(108.0, 53.0, 108.0, 61.0));
    let sheet = SheetId::from_uuid(FixedEnvironment::new().new_uuid());
    let found = detect(
        sheet,
        &[run("Ø0.1", 120.0, 52.0), run("A", 165.0, 52.0)],
        segments,
    );
    assert_eq!(found.proposals.len(), 1, "{found:?}");
    let proposal = &found.proposals[0];
    assert_eq!(proposal.kind, CharacteristicKind::Geometric);
    assert_eq!(proposal.geometric, None);
    assert_eq!(proposal.parse_error.as_ref().map(|e| e.position), Some(0));
    assert_eq!((proposal.upper_limit, proposal.lower_limit), (None, None));
    assert_eq!(
        proposal.confidence.as_ref().map(|c| c.overall),
        Some(permille(300))
    );
    assert_eq!(proposal.validate(), Ok(()));
    assert_eq!(found.claimed_runs, [0, 1]);
}
